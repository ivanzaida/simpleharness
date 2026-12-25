use std::fs;
use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::time::Duration;

use simpleharness_core::worktrees::WorktreeError;
use simpleharness_core::worktrees::table::Stage;
use simpleharness_link::worktree::Stand;
use tokio::time::{sleep, timeout};

use crate::support::project::junction;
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
  let desk = Desk::new().await;
  let row = desk.make("One").await;
  git(top(&row), &["checkout", "--quiet", "--detach"]);
  let made = commit(top(&row), &[("one.txt", "1\n")]);
  let contents = desk.contents(row.id).await;
  assert_eq!((contents.branch, contents.unmerged), (None, 1));
  // As long as it stays, it needs none.
  let held = fs::File::open(top(&row).join("a.txt")).unwrap();
  assert!(desk.remove(row.id).await.is_err());
  assert_eq!(desk.branches(), ["main", "one"]);
  drop(held);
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
async fn worktree_whose_branch_an_agent_has_renamed_goes_on_with_that() {
  let desk = Desk::new().await;
  let row = desk.make("One").await;
  git(top(&row), &["branch", "--move", "better"]);
  let made = commit(top(&row), &[("one.txt", "1\n")]);
  assert_eq!(desk.contents(row.id).await.branch.as_deref(), Some("better"));
  assert_eq!(desk.row(row.id).await.branch, "better");
  fs::remove_dir_all(top(&row)).unwrap();
  let again = desk.restore(row.id).await.unwrap();
  assert_eq!(
    (&*again.branch, git(top(&again), &["rev-parse", "HEAD"])),
    ("better", made)
  );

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

#[tokio::test(flavor = "multi_thread")]
async fn worktree_that_a_program_holds_stays_whole() {
  let desk = Desk::new().await;
  let row = desk.make("One").await;
  write(top(&row), &[("deep/held.txt", "1\n")]);
  let held = OpenOptions::new()
    .read(true)
    .share_mode(1)
    .open(top(&row).join("deep/held.txt"))
    .unwrap();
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
  assert_eq!(desk.stand(row.id).await, Stand::Forgotten);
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
  assert_eq!(desk.stand(row.id).await, Stand::Forgotten);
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
