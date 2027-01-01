use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

use futures_util::future::join_all;
use serde_json::json;
use simpleharness_core::tools::Toolbox;
use simpleharness_core::tools::list_files::ListFiles;
use simpleharness_core::worktrees::WorktreeError;
use simpleharness_core::worktrees::git::GitError;
use simpleharness_core::worktrees::table::Stage;
use simpleharness_link::changes::Lines;
use simpleharness_link::worktree::{Beginning, Obstacle, Stage as Shown, Stand, Worktrees as Possible};

use crate::support::door;
use crate::support::files::{junction, native, remove_link};
use crate::support::project::{call, succeeds};
use crate::support::repository::{Desk, commit, git, git_says, top, write};

mod broken_off;
mod of_chats;
mod of_helpers;
mod of_projects;
mod origin;
mod outside;
mod removed;

async fn possible(desk: &Desk, project: &Path) -> Possible {
  desk.worktrees.possible(project.to_str().unwrap()).await
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_has_its_branch_number_when_it_says_it_is_being_made() {
  let desk = Desk::new().await;
  desk.make("winter").await;
  let (id, chat) = desk.wanted().await.unwrap();
  let seen = Mutex::new(None);
  desk
    .worktrees
    .make_and_say(
      id,
      "winter",
      chat,
      &tokio_util::sync::CancellationToken::new(),
      &|row| *seen.lock().unwrap() = Some((row.stage, row.branch.clone())),
    )
    .await
    .unwrap();
  assert_eq!(seen.into_inner().unwrap(), Some((Stage::Making, "winter-2".to_owned())));
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_is_a_copy_beside_the_project_with_a_branch_of_its_own() {
  let desk = Desk::new().await;
  let head = git(&desk.project, &["rev-parse", "HEAD"]);
  write(
    &desk.project,
    &[("a.txt", "changed\n"), ("new.txt", "new\n"), (".env", "KEY=1\n")],
  );
  let status = git(&desk.project, &["status", "--porcelain"]);
  let from = Beginning {
    branch: Some("main".into()),
    commit: head.clone(),
  };
  let expected = Possible::Possible {
    from: from.clone(),
    uncommitted: 2,
  };
  assert_eq!(possible(&desk, &desk.project).await, expected);

  let (id, chat) = desk.wanted().await.unwrap();
  let listed = desk.chats.listed(chat).await.unwrap().worktree.unwrap();
  assert_eq!(
    (listed.stage, &*listed.folder, &*listed.branch),
    (Shown::Wanted, "", "")
  );
  assert_eq!(desk.stand(id).await, Stand::NotMade);
  desk.is_as_before();

  let row = desk.makes(id, "Last CSV row", chat).await.unwrap();
  let folder = desk.project.join(native(".simpleharness/worktrees/last-csv-row"));
  assert_eq!(top(&row), folder);
  let listed = desk.chats.listed(chat).await.unwrap().worktree.unwrap();
  assert_eq!((listed.stage, &*listed.branch), (Shown::Made, "last-csv-row"));
  assert_eq!((listed.folder.as_ref(), listed.from), (folder.to_str().unwrap(), from));
  assert_eq!(git(&folder, &["symbolic-ref", "HEAD"]), "refs/heads/last-csv-row");
  assert_eq!(git(&folder, &["rev-parse", "HEAD"]), head);
  assert_eq!(git(&folder, &["status", "--porcelain"]), "");
  assert!(fs::read_to_string(folder.join("a.txt")).unwrap().starts_with("one"));
  assert!(!folder.join("new.txt").exists() && !folder.join(".env").exists());

  // Nothing of the project has changed, and git does not see the worktree in it.
  assert_eq!(git(&desk.project, &["status", "--porcelain"]), status);
  assert_eq!(git(&desk.project, &["symbolic-ref", "HEAD"]), "refs/heads/main");
  assert_eq!(possible(&desk, &desk.project).await, expected);
  let exclude = || fs::read_to_string(desk.project.join(".git/info/exclude")).unwrap();
  let before = exclude();
  desk.make("Another").await;
  assert_eq!(exclude(), before);
  // Nor does an agent that looks for a file in the project.
  let tools = door(
    &desk.project,
    &desk.folder.path().join("log.jsonl"),
    vec![Arc::new(ListFiles)],
  );
  let found = tools
    .call("tester", call("list_files", json!({"pattern": "a.txt"})))
    .await;
  assert_eq!(succeeds(found).trim_end(), "a.txt");
  // Whoever makes it a second time gets the same.
  assert_eq!(desk.makes(id, "Another name", chat).await.unwrap(), row);
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_says_what_is_in_it_and_nowhere_else() {
  let desk = Desk::new().await;
  let row = desk.make("Last CSV row").await;
  let folder = top(&row);
  let first = desk.contents(row.id).await;
  assert_eq!((first.commits, first.unmerged, first.uncommitted.count), (0, 0, 0));
  assert_eq!(first.lines, Some(Lines::default()));

  let made = commit(folder, &[("src/csv.rs", "fn rows() {\n}\n")]);
  commit(folder, &[("src/new.rs", "1\n2\n3\n")]);
  write(
    folder,
    &[
      ("a.txt", "one\ntwo\n"),
      ("notes/a b.md", "1\n2"),
      (".env", "KEY=1"),
      ("é.md", ""),
    ],
  );
  let contents = desk.contents(row.id).await;
  assert_eq!(contents.branch.as_deref(), Some("last-csv-row"));
  assert_eq!((contents.commits, contents.unmerged), (2, 2));
  // Two for one in the first commit, three in the second, one in `a.txt` and two in the notes.
  assert_eq!(contents.lines, Some(Lines { added: 8, removed: 1 }));
  assert_eq!(contents.uncommitted.first, ["a.txt", "notes/a b.md", "é.md"]);
  assert_eq!(contents.ignored.first, [".env"]);
  assert_ne!(contents.seen, first.seen);

  // Somebody pushes one of the two, and somebody else takes both.
  git(&desk.project, &["update-ref", "refs/remotes/origin/x", &made]);
  assert_eq!(desk.contents(row.id).await.unmerged, 1);
  git(&desk.project, &["merge", "--quiet", "--ff-only", "last-csv-row"]);
  let merged = desk.contents(row.id).await;
  assert_eq!((merged.commits, merged.unmerged), (2, 0));

  // What was picked is counted, for nobody can say that all of it is there.
  commit(folder, &[("picked.txt", "1\n")]);
  commit(&desk.project, &[("other.txt", "1\n")]);
  git(&desk.project, &["cherry-pick", "last-csv-row"]);
  assert_eq!(desk.contents(row.id).await.unmerged, 1);

  // An agent goes to another branch: what is on its own still counts.
  git(folder, &["switch", "--quiet", "--create", "elsewhere"]);
  commit(folder, &[("elsewhere.txt", "1\n")]);
  let elsewhere = desk.contents(row.id).await;
  assert_eq!(
    (elsewhere.branch.as_deref(), elsewhere.unmerged),
    (Some("elsewhere"), 2)
  );

  git(folder, &["switch", "--quiet", "--orphan", "empty"]);
  write(folder, &[("only-here.txt", "1\n")]);
  let empty = desk.contents(row.id).await;
  assert_eq!((empty.branch.as_deref(), &*empty.commit), (Some("empty"), ""));
  assert!(empty.uncommitted.first.contains(&"only-here.txt".to_owned()));
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_names_what_git_status_does_not() {
  let desk = Desk::new().await;
  let other = desk.folder.path().join("other");
  fs::create_dir_all(&other).unwrap();
  git(&other, &["init", "--quiet"]);
  commit(&other, &[("lib.rs", "")]);
  git(
    &desk.project,
    &["submodule", "--quiet", "add", other.to_str().unwrap(), "vendor/other"],
  );
  commit(&desk.project, &[]);
  let row = desk.make("Hidden").await;
  let folder = top(&row);
  assert_eq!(desk.contents(row.id).await.uncommitted.first, Vec::<String>::new());

  write(folder, &[("vendor/other/notes.md", "1\n")]);
  assert_eq!(git(folder, &["status", "--porcelain"]), "");
  assert_eq!(desk.contents(row.id).await.uncommitted.first, ["vendor/other/"]);
  fs::remove_file(folder.join("vendor/other/notes.md")).unwrap();

  git(folder, &["update-index", "--assume-unchanged", "a.txt"]);
  git(folder, &["update-index", "--skip-worktree", "src/csv.rs"]);
  write(folder, &[("a.txt", "lost\n"), ("src/csv.rs", "lost\n")]);
  git(folder, &["submodule", "--quiet", "update", "--init"]);
  assert_eq!(git(folder, &["status", "--porcelain"]), "");
  let contents = desk.contents(row.id).await;
  assert_eq!(contents.uncommitted.first, ["a.txt", "src/csv.rs", "vendor/other/"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_takes_no_name_that_is_there() {
  let desk = Desk::new().await;
  for branch in ["Last-CSV-row", "routes/x", "tagged-too"] {
    git(&desk.project, &["branch", branch]);
  }
  git(&desk.project, &["tag", "v1"]);
  fs::create_dir_all(desk.project.join(".simpleharness/worktrees/There")).unwrap();
  for (title, name) in [
    ("Last CSV row", "last-csv-row-2"),
    ("routes", "routes-2"),
    ("v1", "v1-2"),
    ("there", "there-2"),
    ("con", "chat-con"),
    ("last csv row", "last-csv-row-3"),
  ] {
    let row = desk.make(title).await;
    assert_eq!(
      (&*row.branch, top(&row).file_name().unwrap().to_str().unwrap()),
      (name, name)
    );
  }
  for title in ["???", "🚢"] {
    let row = desk.make(title).await;
    assert!(row.branch.starts_with("chat-"), "{}", row.branch);
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_of_two_who_want_the_same_at_one_moment_is_two() {
  let desk = Desk::new().await;
  let (_store, chats, others) = Desk::runner(desk.folder.path(), "other", None).await;
  let other = Desk {
    folder: tempfile::tempdir().unwrap(),
    project: desk.project.clone(),
    store: _store,
    chats,
    worktrees: others,
  };
  let made = join_all([&desk, &desk, &other, &other].map(|desk| desk.make("The same"))).await;
  let mut names: Vec<_> = made.iter().map(|row| row.branch.clone()).collect();
  names.sort();
  assert_eq!(names, ["the-same", "the-same-2", "the-same-3", "the-same-4"]);
  for row in &made {
    assert_eq!(
      git(top(row), &["status", "--porcelain", "--branch"]),
      format!("## {}", row.branch)
    );
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_can_begin_from_another_commit() {
  let desk = Desk::new().await;
  let first = git(&desk.project, &["rev-parse", "HEAD"]);
  git(&desk.project, &["branch", "older"]);
  git(&desk.project, &["tag", "v1"]);
  commit(&desk.project, &[("a.txt", "two\n")]);
  for (from, branch) in [
    ("older~0", None),
    ("older", Some("older")),
    ("v1", None),
    (&*first, None),
  ] {
    let (id, chat) = desk.wanted_from(desk.named(), Some(from)).await.unwrap();
    // The branch goes on, but the person has chosen this commit.
    if from == "older" {
      git(&desk.project, &["branch", "--force", "older", "main"]);
    }
    let row = desk.makes(id, from, chat).await.unwrap();
    assert_eq!((row.began.as_ref(), row.from_branch.as_deref()), (&*first, branch));
    assert_eq!(git(top(&row), &["rev-parse", "HEAD"]), first);
  }
  for from in ["nowhere", "--help", "-x", "", "HEAD~99"] {
    let refused = desk.wanted_from(desk.named(), Some(from)).await;
    assert!(
      matches!(refused, Err(WorktreeError::NoSuchCommit { .. })),
      "{from}: {refused:?}"
    );
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_needs_a_repository_with_a_commit() {
  let desk = Desk::empty("app").await;
  let impossible = async |obstacle| assert_eq!(possible(&desk, &desk.project).await, Possible::Impossible(obstacle));
  impossible(Obstacle::NoRepository).await;
  // One that is broken is none, and nobody goes on to the next one above it.
  let above = desk.project.parent().unwrap();
  git(above, &["init", "--quiet", "--initial-branch=above"]);
  commit(above, &[("app/a.txt", "1\n")]);
  fs::create_dir(desk.project.join(".git")).unwrap();
  impossible(Obstacle::NoRepository).await;
  fs::remove_dir(desk.project.join(".git")).unwrap();

  git(&desk.project, &["init", "--quiet", "--initial-branch=main"]);
  let no_commit = || Obstacle::NoCommit {
    branch: Some("main".into()),
  };
  impossible(no_commit()).await;
  let refused = desk.wanted().await.unwrap_err();
  assert!(matches!(refused, WorktreeError::NoCommit), "{refused:?}");

  // An empty one will do, but a folder of which nothing is committed will not.
  commit(&desk.project, &[]);
  fs::remove_file(desk.project.join("a.txt")).unwrap();
  let inside = desk.project.join("inside");
  fs::create_dir(&inside).unwrap();
  assert!(matches!(
    possible(&desk, &desk.project).await,
    Possible::Possible { .. }
  ));
  assert_eq!(possible(&desk, &inside).await, Possible::Impossible(no_commit()));

  let bare = desk.folder.path().join("bare.git");
  git(desk.folder.path(), &["init", "--quiet", "--bare", "bare.git"]);
  fs::remove_dir_all(above.join(".git")).unwrap();
  assert_eq!(possible(&desk, &bare).await, Possible::Impossible(Obstacle::Bare));
  git(&desk.project, &["config", "core.bare", "true"]);
  impossible(Obstacle::Bare).await;
  let gone = desk.folder.path().join("gone");
  assert!(matches!(
    possible(&desk, &gone).await,
    Possible::Impossible(Obstacle::Fault { .. })
  ));
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_of_a_project_inside_a_repository_has_the_same_folder() {
  let desk = Desk::at("all").await;
  let project = desk.project.join("apps").join("[ferry] times");
  commit(
    &desk.project,
    &[("apps/[ferry] times/b.txt", "b\n"), ("apps/f/b.txt", "b\n")],
  );
  write(
    &desk.project,
    &[
      ("a.txt", "outside\n"),
      ("apps/f/b.txt", "x\n"),
      ("apps/[ferry] times/new.txt", "x\n"),
    ],
  );
  let Possible::Possible { uncommitted, .. } = possible(&desk, &project).await else {
    panic!("it is possible")
  };
  assert_eq!(uncommitted, 1);
  let (id, chat) = desk.wanted_from(project.to_str().unwrap(), None).await.unwrap();
  let row = desk.makes(id, "Inside", chat).await.unwrap();
  assert_eq!(top(&row), project.join(native(".simpleharness/worktrees/inside")));
  let folder = row.shown().folder;
  assert_eq!(Path::new(&folder), top(&row).join("apps").join("[ferry] times"));
  assert!(Path::new(&folder).join("b.txt").exists());
  assert_eq!(
    git(&project, &["status", "--porcelain", "."]),
    "?? \"apps/[ferry] times/new.txt\""
  );
  assert_eq!(desk.remove(id).await.unwrap(), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_of_any_kind_of_checkout() {
  let desk = Desk::new().await;
  let beside = desk.folder.path().join("beside");
  git(
    &desk.project,
    &["worktree", "add", "--quiet", "-b", "beside", beside.to_str().unwrap()],
  );
  let (id, chat) = desk.wanted_from(beside.to_str().unwrap(), None).await.unwrap();
  let row = desk.makes(id, "In a worktree", chat).await.unwrap();
  assert_eq!(row.from_branch.as_deref(), Some("beside"));
  assert_eq!(git(&beside, &["status", "--porcelain"]), "");

  let other = desk.folder.path().join("other");
  fs::create_dir_all(&other).unwrap();
  git(&other, &["init", "--quiet", "--initial-branch=main"]);
  commit(&other, &[("lib.rs", "")]);
  git(
    &desk.project,
    &["submodule", "--quiet", "add", other.to_str().unwrap(), "vendor/other"],
  );
  let submodule = desk.project.join("vendor").join("other");
  let (id, chat) = desk.wanted_from(submodule.to_str().unwrap(), None).await.unwrap();
  let row = desk.makes(id, "In a submodule", chat).await.unwrap();
  assert!(top(&row).join("lib.rs").exists());
  assert_eq!(git(&submodule, &["status", "--porcelain"]), "");
  assert!(desk.remove(id).await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_begins_where_the_project_is_at_whatever_goes_on_there() {
  let desk = Desk::new().await;
  let first = git(&desk.project, &["rev-parse", "HEAD"]);
  git(&desk.project, &["switch", "--quiet", "--create", "other"]);
  commit(&desk.project, &[("a.txt", "other\n")]);
  git(&desk.project, &["switch", "--quiet", "main"]);
  let main = commit(&desk.project, &[("a.txt", "main\n")]);
  let began = async |title: &str| {
    let row = desk.make(title).await;
    assert_eq!(git(top(&row), &["status", "--porcelain"]), "");
    (row.began, row.from_branch)
  };

  assert!(git_says(&desk.project, &["merge", "other"]).is_err());
  let status = git(&desk.project, &["status"]);
  assert_eq!(began("In a merge").await, (main.clone(), Some("main".into())));
  assert_eq!(git(&desk.project, &["status"]), status);
  git(&desk.project, &["merge", "--abort"]);

  assert!(git_says(&desk.project, &["rebase", "other"]).is_err());
  let onto = git(&desk.project, &["rev-parse", "other"]);
  assert_eq!(began("In a rebase").await, (onto, None));
  git(&desk.project, &["rebase", "--abort"]);

  git(&desk.project, &["checkout", "--quiet", "--detach", &first]);
  assert_eq!(began("At a commit").await, (first, None));
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn worktree_with_a_path_that_is_too_long_is_none_at_all() {
  // A long repository root can stop git from writing its own objects before checkout.
  let desk = Desk::new().await;
  // On this computer the person may have allowed it for all.
  git(&desk.project, &["config", "core.longpaths", "false"]);
  let room = 250 - desk.named().encode_utf16().count();
  let file = format!("deep/{}.txt", "c".repeat(room - 10));
  commit(&desk.project, &[(&file, "1\n")]);
  let (id, chat) = desk.wanted().await.unwrap();
  let refused = desk.makes(id, "Too long", chat).await.unwrap_err();
  let WorktreeError::Git(GitError::PathTooLong { path }) = &refused else {
    panic!("{refused:?}")
  };
  assert_eq!(*path, file);
  desk.is_as_before();
  assert_eq!(desk.row(id).await.stage, Stage::Wanted);
  git(&desk.project, &["config", "core.longpaths", "true"]);
  let row = desk.makes(id, "Too long", chat).await.unwrap();
  // Longer than any program that knows nothing of it can remove.
  assert!(top(&row).join(&file).to_str().unwrap().encode_utf16().count() > 260);
  assert!(desk.remove(id).await.unwrap().is_empty());
}

#[cfg(not(windows))]
#[tokio::test(flavor = "multi_thread")]
async fn worktree_with_a_name_that_is_too_long_is_none_at_all() {
  let desk = Desk::new().await;
  let file = format!("deep/{}.txt", "c".repeat(300));
  let blob = git(&desk.project, &["rev-parse", "HEAD:a.txt"]);
  let entry = format!("100644,{blob},{file}");
  git(&desk.project, &["update-index", "--add", "--cacheinfo", &entry]);
  git(&desk.project, &["commit", "--quiet", "--message", "too long"]);
  let (id, chat) = desk.wanted().await.unwrap();
  let refused = desk.makes(id, "Too long", chat).await.unwrap_err();
  let WorktreeError::Git(GitError::PathTooLong { path }) = &refused else {
    panic!("{refused:?}")
  };
  assert!(path.starts_with("deep/ccc"), "{path}");
  desk.is_as_before();
  assert_eq!(desk.row(id).await.stage, Stage::Wanted);
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_is_made_only_in_the_project_itself() {
  let desk = Desk::new().await;
  let elsewhere = desk.folder.path().join("elsewhere");
  fs::create_dir(&elsewhere).unwrap();
  junction(&desk.project.join(".simpleharness"), &elsewhere);
  let (id, chat) = desk.wanted().await.unwrap();
  let refused = desk.makes(id, "Elsewhere", chat).await.unwrap_err();
  assert!(refused.told().sentence.contains(".simpleharness"), "{refused}");
  assert_eq!(desk.branches(), ["main"]);
  remove_link(&desk.project.join(".simpleharness"));
  fs::write(desk.project.join(".simpleharness"), "a file").unwrap();
  assert!(desk.makes(id, "Elsewhere", chat).await.is_err());
  assert_eq!(
    (desk.branches(), desk.row(id).await.stage),
    (vec!["main".to_owned()], Stage::Wanted)
  );
}
