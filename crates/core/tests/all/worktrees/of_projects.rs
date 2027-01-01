use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use simpleharness_core::worktrees::WorktreeError;
use simpleharness_core::worktrees::of_projects::Owner;
use simpleharness_core::worktrees::table::Stage;
use simpleharness_link::worktree::{Found, InProject, MadeWithGit, Obstacle, Stand};
use tokio_util::sync::CancellationToken;

use crate::support::files::junction;
use crate::support::repository::{Desk, commit, fails, git, stand_in, top, waits_for_ever, write};

const PATIENCE: Duration = Duration::from_secs(60);

fn by_hand(desk: &Desk, name: &str) -> PathBuf {
  let folder = desk.project.with_file_name(name);
  git(
    &desk.project,
    &["worktree", "add", "--quiet", "-b", name, folder.to_str().unwrap()],
  );
  folder
}

async fn found(desk: &Desk, others: &[&PathBuf], patience: Duration) -> InProject {
  let others = others.iter().map(|folder| folder.to_str().unwrap().to_owned());
  let projects = others.chain([desk.named().to_owned()]).collect();
  desk
    .worktrees
    .in_project(desk.named(), projects, patience)
    .await
    .unwrap()
}

fn kept(worktree: u64, is_lost: bool) -> Found {
  Found::Kept { worktree, is_lost }
}

#[tokio::test(flavor = "multi_thread")]
async fn worktrees_of_a_project_are_those_of_the_app_and_those_made_with_git() {
  let desk = Desk::new().await;
  let first = desk.make("first").await;
  let winter = by_hand(&desk, "winter");
  let is_project = by_hand(&desk, "is-project");
  let second = desk.make("second").await;
  let head = git(&desk.project, &["rev-parse", "HEAD"]);
  let made = Found::MadeWithGit(MadeWithGit {
    folder: winter.to_str().unwrap().to_owned(),
    branch: Some("winter".into()),
    commit: head.clone(),
  });
  let look = async || found(&desk, &[&is_project], PATIENCE).await;
  let all = look().await;
  assert_eq!(all.why_not_all, None);
  assert_eq!(all.all, [kept(second.id, false), made, kept(first.id, false)]);

  git(&winter, &["switch", "--quiet", "--detach"]);
  desk.remove(second.id).await.unwrap();
  fs::remove_dir_all(top(&first)).unwrap();
  let at_none = Found::MadeWithGit(MadeWithGit {
    folder: winter.to_str().unwrap().to_owned(),
    branch: None,
    commit: head,
  });
  let all = look().await.all;
  assert!(all.contains(&kept(first.id, true)) && all.contains(&at_none), "{all:?}");
  assert_eq!(all.len(), 2, "{all:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_has_no_age_if_what_tells_it_has_become_a_link() {
  let desk = Desk::new().await;
  let older = desk.project.with_file_name("older");
  fs::create_dir(&older).unwrap();
  let row = desk.make("first").await;
  by_hand(&desk, "winter");
  let look = async || found(&desk, &[], PATIENCE).await.all;
  let before = look().await;
  assert!(before.len() == 2 && before[1] == kept(row.id, false), "{before:?}");
  let named = desk.project.join(".git/worktrees/first/commondir");
  fs::remove_file(&named).unwrap();
  junction(&named, &older);
  let after = look().await;
  assert!(
    after.contains(&kept(row.id, false)) && after != before,
    "the age of the other folder would leave it behind: {after:?}"
  );
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_whose_folder_is_gone_is_forgotten_and_its_branch_stays() {
  let desk = Desk::new().await;
  let (gone, replaced) = (desk.make("gone").await, desk.make("replaced").await);
  for row in [&gone, &replaced] {
    let refused = desk.worktrees.forget_gone(row.id).await;
    assert!(matches!(refused, Err(WorktreeError::ChangedSince)), "{refused:?}");
    fs::remove_dir_all(top(row)).unwrap();
  }
  write(top(&replaced), &[("theirs.txt", "1")]);
  for row in [&gone, &replaced] {
    desk.worktrees.forget_gone(row.id).await.unwrap();
    assert_eq!(desk.row(row.id).await.stage, Stage::Removed);
  }
  assert_eq!(
    desk.branches(),
    ["gone", "main", "replaced"],
    "also though all of them are merged"
  );
  assert!(top(&replaced).join("theirs.txt").exists());
  assert_eq!(found(&desk, &[], PATIENCE).await.all, []);
  desk.restore(gone.id).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_is_not_looked_at_for_ever_if_git_hangs_there() {
  let mut desk = Desk::new().await;
  let row = desk.make("first").await;
  let (reached, then) = waits_for_ever(desk.folder.path());
  let git = stand_in(desk.folder.path(), "status", &then, false);
  desk.again(Some(git)).await;
  let listed = found(&desk, &[], PATIENCE).await;
  assert_eq!((listed.all, listed.why_not_all), (vec![kept(row.id, false)], None));
  let row = desk.row(row.id).await;
  let stand = desk.worktrees.stand_within(&row, Duration::from_secs(5)).await;
  assert!(reached.exists());
  assert_eq!(stand.unwrap(), Stand::Unknown(Obstacle::DoesNotAnswer));
  let next = desk.worktrees.stand_within(&row, PATIENCE).await.unwrap();
  assert!(matches!(next, Stand::There(_)), "{next:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn worktrees_of_the_app_are_named_also_if_git_cannot_say_which_there_are() {
  let mut desk = Desk::new().await;
  let row = desk.make("first").await;
  by_hand(&desk, "winter");
  for (then, patience) in [
    (fails("no"), PATIENCE),
    (waits_for_ever(desk.folder.path()).1, Duration::from_secs(2)),
  ] {
    let git = stand_in(desk.folder.path(), "worktree", &then, false);
    desk.again(Some(git)).await;
    let all = found(&desk, &[], patience).await;
    assert_eq!(all.all, [kept(row.id, false)]);
    match all.why_not_all {
      Some(Obstacle::Fault { said }) => assert!(said.contains("no") && patience == PATIENCE, "{said}"),
      Some(Obstacle::DoesNotAnswer) => assert_ne!(patience, PATIENCE),
      other => panic!("{other:?}"),
    }
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_made_with_git_says_what_is_in_it_and_nowhere_else() {
  let desk = Desk::new().await;
  let winter = by_hand(&desk, "winter");
  let look = async |folder: &PathBuf| {
    let folder = folder.to_str().unwrap();
    desk
      .worktrees
      .stand_of_made_with_git(desk.named(), folder, PATIENCE)
      .await
      .unwrap()
  };
  let counts = async || {
    let contents = Desk::there(look(&winter).await);
    (contents.commits, contents.unmerged, contents.uncommitted.count)
  };
  assert_eq!(counts().await, (0, 0, 0));
  commit(&winter, &[("b.txt", "1\n")]);
  commit(&winter, &[("b.txt", "2\n")]);
  write(&winter, &[("left.txt", "x")]);
  assert_eq!(counts().await, (2, 2, 1));
  git(&desk.project, &["merge", "--quiet", "winter"]);
  assert_eq!(counts().await, (2, 0, 1));

  let stranger = desk.project.with_file_name("stranger");
  fs::create_dir(&stranger).unwrap();
  git(&stranger, &["init", "--quiet"]);
  assert_eq!(look(&stranger).await, Stand::Gone, "it is none of this project");
  fs::remove_dir_all(&winter).unwrap();
  assert_eq!(look(&winter).await, Stand::Gone);
  git(&stranger, &["init", "--quiet", winter.to_str().unwrap()]);
  assert_eq!(look(&winter).await, Stand::Replaced);
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_belongs_to_the_chat_that_works_in_it_before_the_one_that_has_made_it() {
  let desk = Desk::new().await;
  let (own, chat) = desk.wanted().await.unwrap();
  desk.makes(own, "own", chat).await.unwrap();
  let given_up = CancellationToken::new();
  let made = desk
    .worktrees
    .make_for_chat(chat, desk.named(), desk.named(), "winter", &given_up);
  let made = made.await.unwrap().row.id;
  let wanted = desk.worktrees.wanted_beside(desk.named(), desk.named()).await.unwrap();
  let of_helper = desk.worktrees.give_to_helper(chat, 3, wanted).await.unwrap();
  let owner = |helper| Owner { chat, helper };
  assert_eq!(
    desk.worktrees.owners().await.unwrap(),
    BTreeMap::from([(own, owner(None)), (made, owner(None)), (of_helper, owner(Some(3)))])
  );
}
