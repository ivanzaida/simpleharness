use std::fs;
use std::path::Path;
use std::time::Duration;

use simpleharness_core::worktrees::WorktreeError;
use simpleharness_core::worktrees::table::Stage;
use simpleharness_link::worktree::Stand;
use tokio::time::{sleep, timeout};

use crate::support::files::junction;
#[cfg(windows)]
use crate::support::files::nobody_changes;
use crate::support::repository::{Desk, commit, git, top, write};

/// The folder itself is gone at once, and what was in it a moment later.
async fn nothing_is_left(desk: &Desk) {
  let gone = async {
    while !desk.left().is_empty() {
      sleep(Duration::from_millis(20)).await;
    }
  };
  assert!(
    timeout(Duration::from_secs(20), gone).await.is_ok(),
    "{:?}",
    desk.left()
  );
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_goes_only_with_what_the_person_was_told_of() {
  let desk = Desk::new().await;
  let row = desk.make("Last CSV row").await;
  write(top(&row), &[("notes.md", "1\n")]);
  let told = desk.contents(row.id).await;
  assert_eq!(told.uncommitted.first, ["notes.md"]);
  write(top(&row), &[("more.md", "1\n")]);
  let refused = desk.worktrees.remove(row.id, &told.seen).await.unwrap_err();
  assert!(matches!(refused, WorktreeError::ChangedSince), "{refused:?}");
  assert!(desk.worktrees.remove(row.id, "").await.is_err());
  assert!(top(&row).join("notes.md").exists());

  // What git ignores is lost as well.
  let told = desk.contents(row.id).await;
  assert_eq!(told.ignored.count, 0);
  write(top(&row), &[(".env", "KEY=1\n")]);
  let refused = desk.worktrees.remove(row.id, &told.seen).await.unwrap_err();
  assert!(matches!(refused, WorktreeError::ChangedSince), "{refused:?}");
  let told = desk.contents(row.id).await;
  write(top(&row), &[(".gitignore", "")]);
  assert!(desk.worktrees.remove(row.id, &told.seen).await.is_err());
  assert!(top(&row).join(".env").exists());

  // The same file with other words in it is no other file.
  let told = desk.contents(row.id).await;
  write(top(&row), &[("more.md", "1\n2\n")]);
  assert_eq!(
    desk.worktrees.remove(row.id, &told.seen).await.unwrap(),
    Vec::<String>::new()
  );
  assert_eq!(desk.stand(row.id).await, Stand::Gone);
  assert_eq!(desk.row(row.id).await.stage, Stage::Removed);
  nothing_is_left(&desk).await;
  desk.is_as_before();
  assert_eq!(desk.worktrees.remove(row.id, "").await.unwrap(), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_with_a_new_file_in_a_folder_that_was_named_as_a_whole_is_not_removed() {
  let desk = Desk::new().await;
  let other = desk.folder.path().join("other");
  write(&other, &[("lib.rs", "")]);
  git(&other, &["init", "--quiet"]);
  commit(&other, &[]);
  commit(&desk.project, &[(".gitignore", "exports/\n")]);
  git(
    &desk.project,
    &["submodule", "--quiet", "add", other.to_str().unwrap(), "vendor"],
  );
  commit(&desk.project, &[]);
  let row = desk.make("One").await;
  let elsewhere = desk.folder.path().join("elsewhere");
  write(&elsewhere, &[("one.txt", "1")]);
  write(top(&row), &[("exports/deep/one.csv", "1"), ("vendor/one.rs", "1")]);
  junction(&top(&row).join("exports/link"), &elsewhere);

  for name in ["exports/two.csv", "exports/deep/two.csv", "vendor/two.rs"] {
    let told = desk.contents(row.id).await;
    assert_eq!(told.ignored.first, ["exports/"]);
    assert_eq!(told.uncommitted.first, ["vendor/"]);
    write(top(&row), &[(name, "2")]);
    let refused = desk.worktrees.remove(row.id, &told.seen).await.unwrap_err();
    assert!(matches!(refused, WorktreeError::ChangedSince), "{name}: {refused:?}");
    assert!(top(&row).join(name).exists());
  }
  let told = desk.contents(row.id).await;
  write(&elsewhere, &[("two.txt", "2")]);
  desk.worktrees.remove(row.id, &told.seen).await.unwrap();
  nothing_is_left(&desk).await;
  assert!(elsewhere.join("one.txt").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_leaves_its_branch_as_long_as_something_is_only_there() {
  let desk = Desk::new().await;
  let row = desk.make("One").await;
  let made = commit(top(&row), &[("one.txt", "1\n")]);
  assert_eq!(desk.remove(row.id).await.unwrap(), ["one"]);
  assert_eq!(desk.branches(), ["main", "one"]);
  // Made again it has all that was committed, also once the branch itself is gone.
  let again = desk.restore(row.id).await.unwrap();
  assert_eq!((&again.top, &again.branch), (&row.top, &row.branch));
  assert!(top(&again).join("one.txt").exists());
  desk.contents(row.id).await;
  assert_eq!(desk.remove(row.id).await.unwrap(), ["one"]);
  git(&desk.project, &["branch", "--quiet", "--delete", "--force", "one"]);
  let again = desk.restore(row.id).await.unwrap();
  assert_eq!(git(top(&again), &["rev-parse", "HEAD"]), made);
  assert_eq!(git(top(&again), &["symbolic-ref", "HEAD"]), "refs/heads/one");

  // Once another computer has all of it, it can go.
  git(&desk.project, &["update-ref", "refs/remotes/origin/one", &made]);
  assert_eq!(desk.remove(row.id).await.unwrap(), Vec::<String>::new());
  assert_eq!(desk.branches(), ["main"]);
}

/// Git asks which of the two is meant instead of answering.
#[tokio::test(flavor = "multi_thread")]
async fn worktree_with_files_that_are_called_like_its_commits_can_be_removed() {
  let desk = Desk::new().await;
  commit(&desk.project, &[("head", "1\n")]);
  let row = desk.make("One").await;
  assert_eq!(desk.contents(row.id).await.uncommitted.count, 0);
  commit(top(&row), &[("one.txt", "1\n")]);
  let since = format!("{}..HEAD", row.began);
  write(top(&row), &[(&since, "1\n"), ("refs/heads/one", "1\n")]);
  let contents = desk.contents(row.id).await;
  assert_eq!((contents.commits, contents.unmerged), (1, 1));
  assert_eq!(contents.uncommitted.first, [&*since, "refs/heads/one"]);
  assert_eq!(desk.remove(row.id).await.unwrap(), ["one"]);

  let again = desk.restore(row.id).await.unwrap();
  fs::remove_file(top(&again).join("head")).unwrap();
  write(top(&again), &[("HEAD/new.txt", "1\n")]);
  assert_eq!(desk.contents(row.id).await.uncommitted.first, ["HEAD/new.txt", "head"]);
  assert_eq!(desk.remove(row.id).await.unwrap(), ["one"]);
  nothing_is_left(&desk).await;
}

/// Otherwise each would go because the other one has the same.
#[tokio::test(flavor = "multi_thread")]
async fn worktree_and_another_with_the_same_commits_leave_one_branch() {
  for _ in 0..3 {
    let desk = Desk::new().await;
    let (one, two) = (desk.make("One").await, desk.make("Two").await);
    let made = commit(top(&one), &[("one.txt", "1\n")]);
    git(top(&two), &["reset", "--quiet", "--hard", &made]);
    let (first, second) = tokio::join!(desk.remove(one.id), desk.remove(two.id));
    let left: Vec<_> = first.unwrap().into_iter().chain(second.unwrap()).collect();
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!(desk.branches(), ["main", &left[0]]);
    assert_eq!(git(&desk.project, &["rev-parse", &left[0]]), made);
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_without_a_branch_leaves_one_for_its_commits() {
  for kept_as in ["files", "reftable"] {
    leaves_a_branch_for_its_commits(Desk::with_references("app", kept_as).await).await;
  }
}

async fn leaves_a_branch_for_its_commits(desk: Desk) {
  let row = desk.make("One").await;
  git(top(&row), &["checkout", "--quiet", "--detach"]);
  let made = commit(top(&row), &[("one.txt", "1\n")]);
  let contents = desk.contents(row.id).await;
  assert_eq!((contents.branch, contents.unmerged), (None, 1));
  // As long as it stays, it needs none.
  if cfg!(windows) {
    let held = fs::File::open(top(&row).join("a.txt")).unwrap();
    assert!(desk.remove(row.id).await.is_err());
    assert_eq!(desk.branches(), ["main", "one"]);
    drop(held);
  }
  assert_eq!(desk.remove(row.id).await.unwrap(), ["one-2"]);
  assert_eq!(desk.branches(), ["main", "one-2"]);
  assert_eq!(git(&desk.project, &["rev-parse", "one-2"]), made);

  // Also if somebody has deleted the folder before.
  for is_restored in [true, false] {
    let row = desk.make("Two").await;
    git(top(&row), &["checkout", "--quiet", "--detach"]);
    let made = commit(top(&row), &[("two.txt", if is_restored { "1\n" } else { "2\n" })]);
    fs::remove_dir_all(top(&row)).unwrap();
    match is_restored {
      true => drop(desk.restore(row.id).await.unwrap()),
      false => drop(desk.worktrees.remove(row.id, "").await.unwrap()),
    }
    let holding = git(
      &desk.project,
      &["branch", "--contains", &made, "--format=%(refname:short)"],
    );
    assert_eq!(holding, if is_restored { "two-2" } else { "two-3-2" });
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_at_a_branch_without_a_commit_can_be_removed_and_made_again() {
  for (kept_as, now) in [("files", "clean"), ("reftable", "clean"), ("files", "one")] {
    let desk = Desk::with_references("app", kept_as).await;
    let row = desk.make("One").await;
    let made = commit(top(&row), &[("one.txt", "1\n")]);
    desk.contents(row.id).await;
    if now != "one" {
      git(top(&row), &["checkout", "--quiet", "--orphan", now]);
    }
    git(top(&row), &["update-ref", "-d", "refs/heads/one"]);
    let contents = desk.contents(row.id).await;
    assert_eq!((contents.branch.as_deref(), &*contents.commit), (Some(now), ""));
    assert_eq!(desk.row(row.id).await.last, made);
    assert_eq!(desk.remove(row.id).await.unwrap(), Vec::<String>::new());
    assert_eq!(desk.branches(), ["main"]);
    let again = desk.restore(row.id).await.unwrap();
    assert_eq!(
      (&*again.branch, git(top(&again), &["rev-parse", "HEAD"])),
      ("one", made)
    );
  }
}

/// It does so by itself with what is older than 90 days.
#[tokio::test(flavor = "multi_thread")]
async fn worktree_goes_on_with_its_branch_when_git_has_cleared_the_log_of_that() {
  for kept_as in ["files", "reftable"] {
    let desk = Desk::with_references("app", kept_as).await;
    let clear = || _ = git(&desk.project, &["reflog", "expire", "--expire=now", "--all"]);
    let row = desk.make("One").await;
    let first = commit(top(&row), &[("one.txt", "1\n")]);
    desk.contents(row.id).await;
    clear();
    let made = commit(top(&row), &[("two.txt", "1\n")]);
    fs::remove_dir_all(top(&row)).unwrap();
    assert_eq!(desk.worktrees.remove(row.id, "").await.unwrap(), ["one"]);
    let again = desk.restore(row.id).await.unwrap();
    assert_eq!(
      (&*again.branch, git(top(&again), &["rev-parse", "HEAD"])),
      ("one", made.clone())
    );

    // Nobody can say any more who has made it, so it stays.
    git(&desk.project, &["merge", "--quiet", "--ff-only", "one"]);
    assert_eq!(desk.remove(row.id).await.unwrap(), Vec::<String>::new());
    assert_eq!(desk.branches(), ["main", "one"]);

    // Without the last commit it is none to go on with.
    git(&desk.project, &["branch", "--quiet", "--force", "one", &first]);
    clear();
    let again = desk.restore(row.id).await.unwrap();
    assert_eq!(
      (&*again.branch, git(top(&again), &["rev-parse", "HEAD"])),
      ("one-2", made)
    );
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_takes_no_branch_of_somebody_else_with_it() {
  for (kept_as, is_older) in [("files", true), ("reftable", true), ("files", false)] {
    let desk = Desk::with_references("app", kept_as).await;
    let their_own = || _ = git(&desk.project, &["branch", "develop"]);
    if is_older {
      their_own();
    }
    let row = desk.make("One").await;
    if !is_older {
      their_own();
    }
    commit(top(&row), &[("one.txt", "1\n")]);
    git(top(&row), &["checkout", "--quiet", "develop"]);
    git(top(&row), &["merge", "--quiet", "one"]);
    git(top(&row), &["branch", "--quiet", "--delete", "one"]);
    let made = git(top(&row), &["rev-parse", "HEAD"]);
    git(&desk.project, &["update-ref", "refs/remotes/origin/develop", &made]);
    assert_eq!(desk.contents(row.id).await.branch.as_deref(), Some("develop"));
    assert_eq!(desk.row(row.id).await.branch, "develop");
    assert_eq!(desk.remove(row.id).await.unwrap(), Vec::<String>::new());
    assert_eq!(desk.branches(), ["develop", "main"]);

    let again = desk.restore(row.id).await.unwrap();
    assert_eq!(
      (&*again.branch, git(top(&again), &["rev-parse", "HEAD"])),
      ("develop", made)
    );
    desk.remove(row.id).await.unwrap();
    assert_eq!(desk.branches(), ["develop", "main"]);
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_does_not_go_on_with_the_branch_of_another_of_the_same_name() {
  let desk = Desk::new().await;
  let first = desk.make("Fix tests").await;
  let made = commit(top(&first), &[("a.txt", "first\n")]);
  git(&desk.project, &["merge", "--quiet", "--ff-only", "fix-tests"]);
  assert_eq!(desk.remove(first.id).await.unwrap(), Vec::<String>::new());
  let second = desk.make("Fix tests").await;
  assert_eq!((&second.top, &*second.branch), (&first.top, "fix-tests"));
  let theirs = commit(top(&second), &[("a.txt", "second\n")]);

  let again = desk.restore(first.id).await.unwrap();
  assert_eq!(
    (&*again.branch, git(top(&again), &["rev-parse", "HEAD"])),
    ("fix-tests-2", made)
  );
  desk.remove(first.id).await.unwrap();
  assert_eq!(git(&desk.project, &["rev-parse", "fix-tests"]), theirs);
  assert_eq!(desk.contents(second.id).await.commit, theirs);

  // Also once the folder of the other one is gone, and only its branch is left.
  desk.remove(second.id).await.unwrap();
  let again = desk.restore(first.id).await.unwrap();
  assert_eq!(again.branch, "fix-tests-2");
  desk.remove(first.id).await.unwrap();
  assert_eq!(desk.branches(), ["fix-tests", "main"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_whose_branch_an_agent_has_renamed_goes_on_with_that() {
  for kept_as in ["files", "reftable"] {
    goes_on_with_a_new_name(Desk::with_references("app", kept_as).await).await;
  }
}

async fn goes_on_with_a_new_name(desk: Desk) {
  let row = desk.make("One").await;
  git(top(&row), &["branch", "--move", "feature/good"]);
  git(top(&row), &["branch", "--move", "feature/better"]);
  let made = commit(top(&row), &[("one.txt", "1\n")]);
  assert_eq!(desk.contents(row.id).await.branch.as_deref(), Some("feature/better"));
  assert_eq!(desk.row(row.id).await.branch, "feature/better");
  fs::remove_dir_all(top(&row)).unwrap();
  let again = desk.restore(row.id).await.unwrap();
  assert_eq!(
    (&*again.branch, git(top(&again), &["rev-parse", "HEAD"])),
    ("feature/better", made)
  );
  assert!(again.top.ends_with("feature-better"), "{}", again.top);

  // One that it has made beside its own is only named.
  git(top(&again), &["switch", "--quiet", "--create", "beside"]);
  commit(top(&again), &[("two.txt", "1\n")]);
  let mut left = desk.remove(row.id).await.unwrap();
  left.sort();
  assert_eq!(left, ["beside"]);
  assert_eq!(desk.branches(), ["beside", "main"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_takes_nothing_with_it_that_lies_behind_a_link() {
  let desk = Desk::new().await;
  let row = desk.make("One").await;
  let elsewhere = desk.folder.path().join("elsewhere");
  write(&elsewhere, &[("precious.txt", "1\n"), ("deep/precious.txt", "1\n")]);
  junction(&top(&row).join("link"), &elsewhere);
  junction(&top(&row).join("target"), &elsewhere);
  let deep = top(&row)
    .join("node_modules")
    .join("x".repeat(100))
    .join("y".repeat(100));
  fs::create_dir_all(format!(r"\\?\{}", deep.display())).unwrap();
  let read_only = top(&row).join("read-only.txt");
  fs::write(&read_only, "1").unwrap();
  let mut rights = fs::metadata(&read_only).unwrap().permissions();
  rights.set_readonly(true);
  fs::set_permissions(&read_only, rights).unwrap();
  desk.remove(row.id).await.unwrap();
  nothing_is_left(&desk).await;
  assert!(elsewhere.join("precious.txt").exists() && elsewhere.join("deep/precious.txt").exists());

  // Also if the whole folder has become one.
  let row = desk.make("Two").await;
  fs::remove_dir_all(top(&row)).unwrap();
  junction(top(&row), &elsewhere);
  assert_eq!(desk.stand(row.id).await, Stand::Replaced);
  desk.worktrees.remove(row.id, "").await.unwrap();
  assert!(elsewhere.join("precious.txt").exists() && top(&row).join("precious.txt").exists());
}

/// macOS lets a folder go whoever has something open in it.
#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn worktree_that_a_program_holds_stays_whole() {
  let desk = Desk::new().await;
  let row = desk.make("One").await;
  write(top(&row), &[("deep/held.txt", "1\n")]);
  let held = nobody_changes(&top(&row).join("deep/held.txt"));
  let refused = desk.remove(row.id).await.unwrap_err();
  assert!(matches!(refused, WorktreeError::InUse { .. }), "{refused:?}");
  assert!(
    refused.told().whole().sentence.ends_with("nothing was removed."),
    "{refused}"
  );
  assert_eq!(desk.contents(row.id).await.uncommitted.first, ["deep/held.txt"]);
  assert!(top(&row).join("a.txt").exists());
  drop(held);
  assert_eq!(desk.remove(row.id).await.unwrap(), Vec::<String>::new());
  nothing_is_left(&desk).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_with_another_one_in_it_stays() {
  let desk = Desk::new().await;
  let row = desk.make("One").await;
  let inner = top(&row).join("ignored").join("inner");
  write(top(&row), &[(".gitignore", "ignored/\n")]);
  git(
    top(&row),
    &["worktree", "add", "--quiet", "-b", "inner", inner.to_str().unwrap()],
  );
  let refused = desk.remove(row.id).await.unwrap_err();
  assert!(
    matches!(&refused, WorktreeError::HoldsAnother { folder } if folder.ends_with("inner")),
    "{refused:?}"
  );
  git(top(&row), &["worktree", "remove", "--force", inner.to_str().unwrap()]);
  desk.remove(row.id).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_that_somebody_else_has_removed_can_be_made_again() {
  let desk = Desk::new().await;
  let row = desk.make("One").await;
  let made = commit(top(&row), &[("one.txt", "1\n")]);
  desk.contents(row.id).await;
  for (number, how) in [&["worktree", "remove", "--force", &row.top][..], &["worktree", "prune"]]
    .into_iter()
    .enumerate()
  {
    if number == 1 {
      fs::remove_dir_all(top(&row)).unwrap();
      assert_eq!(desk.stand(row.id).await, Stand::Gone);
    }
    git(&desk.project, how);
    assert_eq!(desk.stand(row.id).await, Stand::Gone);
    let again = desk.restore(row.id).await.unwrap();
    assert_eq!(
      (&again.top, git(top(&again), &["rev-parse", "HEAD"])),
      (&row.top, made.clone())
    );
    assert_eq!(desk.restore(row.id).await.unwrap(), again);
  }
  // Without git: what it still has of the folder is no obstacle.
  fs::remove_dir_all(top(&row)).unwrap();
  desk.restore(row.id).await.unwrap();
  assert_eq!(desk.contents(row.id).await.uncommitted.count, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_that_has_moved_is_left_there_and_a_new_one_gets_another_branch() {
  let desk = Desk::new().await;
  let row = desk.make("One").await;
  let made = commit(top(&row), &[("one.txt", "1\n")]);
  let moved = desk.folder.path().join("moved");
  git(&desk.project, &["worktree", "move", &row.top, moved.to_str().unwrap()]);
  assert_eq!(desk.stand(row.id).await, Stand::Gone);
  let again = desk.restore(row.id).await.unwrap();
  assert_eq!(
    (&*again.branch, git(top(&again), &["rev-parse", "HEAD"])),
    ("one-2", made)
  );
  assert_eq!(git(&moved, &["status", "--porcelain", "--branch"]), "## one");
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_that_cannot_be_restored_goes_unseen_if_the_person_says_so() {
  for (number, breaks) in ["deleted", "made anew", "damaged"].into_iter().enumerate() {
    let desk = Desk::new().await;
    let row = desk.make("One").await;
    commit(top(&row), &[("one.txt", "1\n")]);
    write(top(&row), &[("new.txt", "1\n")]);
    let own = desk.project.join(".git");
    match number {
      2 => fs::rename(own.join("objects"), own.join("away")).unwrap(),
      _ => fs::remove_dir_all(&own).unwrap(),
    }
    if number == 1 {
      git(&desk.project, &["init", "--quiet", "--initial-branch=main"]);
      commit(&desk.project, &[]);
      git(&desk.project, &["branch", "one"]);
    }
    let Stand::Forgotten { unseen: Some(unseen) } = desk.stand(row.id).await else {
      panic!("{breaks}: {:?}", desk.stand(row.id).await)
    };
    assert!(desk.restore(row.id).await.is_err(), "{breaks}");
    let refused = desk.worktrees.remove(row.id, "").await.unwrap_err();
    assert!(matches!(refused, WorktreeError::ChangedSince), "{breaks}: {refused:?}");
    assert!(top(&row).join("new.txt").exists());
    let removed = desk.worktrees.remove(row.id, &unseen).await.unwrap();
    assert_eq!(removed, Vec::<String>::new(), "{breaks}");
    assert!(!top(&row).exists());
    assert_eq!(desk.row(row.id).await.stage, Stage::Removed);
    if number == 1 {
      assert_eq!(desk.branches(), ["main", "one"]);
    }
  }

  // Git still knows this one, although it does not know the project.
  let desk = Desk::new().await;
  let row = desk.make("One").await;
  commit(top(&row), &[("one.txt", "1\n")]);
  let head = desk.project.join(".git/HEAD");
  fs::rename(&head, desk.project.join("HEAD")).unwrap();
  assert_eq!(desk.remove(row.id).await.unwrap(), ["one"]);
  fs::rename(desk.project.join("HEAD"), head).unwrap();
  assert_eq!(desk.branches(), ["main", "one"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_in_whose_place_is_something_else_is_made_beside_it() {
  let desk = Desk::new().await;
  let row = desk.make("One").await;
  git(&desk.project, &["worktree", "remove", &row.top]);
  git(&desk.project, &["worktree", "add", "--quiet", "-b", "theirs", &row.top]);
  write(top(&row), &[("theirs.txt", "1\n")]);
  assert_eq!(desk.stand(row.id).await, Stand::Replaced);
  let again = desk.restore(row.id).await.unwrap();
  assert_eq!(
    (&*again.branch, top(&again).file_name().unwrap().to_str()),
    ("one", Some("one-2"))
  );
  assert!(Path::new(&row.top).join("theirs.txt").exists());

  // What an agent makes in a folder that is gone is no worktree either, and git would take it for the project.
  fs::remove_dir_all(top(&again)).unwrap();
  write(top(&again), &[("a.txt", "1\n")]);
  assert_eq!(desk.stand(row.id).await, Stand::Replaced);
  desk.worktrees.remove(row.id, "").await.unwrap();
  assert!(top(&again).join("a.txt").exists());
}

/// Whoever runs `git worktree prune` in Linux on the same disk finds none of the folders of Windows.
#[tokio::test(flavor = "multi_thread")]
async fn worktree_that_git_has_forgotten_keeps_what_is_not_committed() {
  let desk = Desk::new().await;
  let row = desk.make("One").await;
  let made = commit(top(&row), &[("one.txt", "1\n")]);
  write(top(&row), &[("a.txt", "changed\n"), ("new.txt", "1\n")]);
  let forget = || {
    let aside = top(&row).with_file_name("aside");
    fs::rename(top(&row), &aside).unwrap();
    git(&desk.project, &["worktree", "prune"]);
    fs::rename(aside, top(&row)).unwrap();
  };
  forget();
  assert_eq!(desk.stand(row.id).await, Stand::Forgotten { unseen: None });
  let refused = desk.worktrees.remove(row.id, "").await.unwrap_err();
  assert!(matches!(refused, WorktreeError::Forgotten { .. }), "{refused:?}");
  desk.restore(row.id).await.unwrap();
  let contents = desk.contents(row.id).await;
  assert_eq!((contents.branch.as_deref(), contents.commit), (Some("one"), made));
  assert_eq!(contents.uncommitted.first, ["a.txt", "new.txt"]);

  // The runner has ended after git knew the folder again, and before the folder knew its new part of `.git`.
  let old = fs::read_to_string(top(&row).join(".git")).unwrap();
  desk.restore(row.id).await.unwrap();
  fs::write(
    top(&row).join(".git"),
    old.replace(".git/worktrees/", ".git/worktrees/gone-"),
  )
  .unwrap();
  assert_eq!(desk.stand(row.id).await, Stand::Forgotten { unseen: None });
  desk.restore(row.id).await.unwrap();
  let contents = desk.contents(row.id).await;
  assert_eq!(
    (contents.branch.as_deref(), contents.uncommitted.count),
    (Some("one"), 2)
  );

  forget();
  git(&desk.project, &["switch", "--quiet", "one"]);
  desk.restore(row.id).await.unwrap();
  let contents = desk.contents(row.id).await;
  assert_eq!((contents.branch, contents.uncommitted.count), (None, 2));
  desk.remove(row.id).await.unwrap();
  nothing_is_left(&desk).await;
}
