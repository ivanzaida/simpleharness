use std::time::Duration;

use simpleharness_core::worktrees::WorktreeError;
use simpleharness_core::worktrees::of_chats::{CheckedOut, instead_of};
use simpleharness_core::worktrees::table::Stage;
use tokio::time::{sleep, timeout};
use tokio_util::sync::CancellationToken;

use crate::support::files::native;
use crate::support::repository::{Desk, git, is_there, stand_in, top, waits_for_ever, write};

#[test]
fn worktree_of_an_agent_has_the_rules_for_names_of_all_others() {
  let longest = "w".repeat(40);
  for name in ["winter", "fix-csv-2", "v1", &longest] {
    assert_eq!(instead_of(name), None, "{name}");
  }
  let too_long = "w".repeat(41);
  for (name, instead) in [
    ("Winter", "winter"),
    ("winter feed", "winter-feed"),
    ("a--b-", "a-b"),
    ("feature/csv", "feature-csv"),
    (&*too_long, &*longest),
  ] {
    assert_eq!(instead_of(name).as_deref(), Some(instead), "{name}");
  }
  for name in ["", "..", "-", "con", "head", "ж"] {
    let instead = instead_of(name).unwrap_or_else(|| panic!("{name} is allowed"));
    assert_eq!(instead_of(&instead), None, "{name}: {instead}");
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_of_an_agent_gets_no_other_name_and_leaves_nothing_if_that_is_taken() {
  let desk = Desk::new().await;
  let (_, chat) = desk.wanted().await.unwrap();
  let make = async |name: &str| {
    let given_up = CancellationToken::new();
    let make = desk
      .worktrees
      .make_for_chat(chat, desk.named(), desk.named(), name, &given_up);
    make.await
  };
  write(&desk.project, &[("loose.txt", "1")]);
  let made = make("winter").await.unwrap();
  let own = desk.project.join(native(".simpleharness/worktrees/winter"));
  assert_eq!(top(&made.row), own);
  assert_eq!(made.uncommitted.first, ["loose.txt"]);
  assert_eq!(desk.worktrees.made_by_chats(made.row.id).await.unwrap(), [chat]);
  let is_at = async |branch: &str| desk.worktrees.checked_out(desk.named(), branch).await.unwrap();
  assert_eq!(is_at("winter").await, Some(CheckedOut::InAWorktree(own)));
  assert_eq!(
    is_at("main").await,
    Some(CheckedOut::InTheRepository(desk.project.clone()))
  );
  assert_eq!(is_at("nowhere").await, None);

  for name in ["winter", "main"] {
    let taken = make(name).await.unwrap_err();
    assert!(matches!(taken, WorktreeError::NameTaken { .. }), "{taken:?}");
  }
  assert_eq!(desk.worktrees.of_chat(chat).await.unwrap().len(), 1);
  assert_eq!(desk.branches(), ["main", "winter"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_of_an_agent_names_files_that_git_looks_away_from() {
  let desk = Desk::new().await;
  let (_, chat) = desk.wanted().await.unwrap();
  git(&desk.project, &["update-index", "--assume-unchanged", "a.txt"]);
  git(&desk.project, &["update-index", "--skip-worktree", "src/csv.rs"]);
  write(&desk.project, &[("a.txt", "new\n"), ("src/csv.rs", "new\n")]);
  assert_eq!(git(&desk.project, &["status", "--porcelain"]), "");
  let given_up = CancellationToken::new();
  let make = desk
    .worktrees
    .make_for_chat(chat, desk.named(), desk.named(), "winter", &given_up);
  assert_eq!(make.await.unwrap().uncommitted.first, ["a.txt", "src/csv.rs"]);
}

/// The program is killed, or the computer loses its power.
#[tokio::test(flavor = "multi_thread")]
async fn worktree_of_an_agent_that_a_crash_has_cut_off_is_no_longer_one_of_its_chat() {
  for (word, is_after) in [("update-ref", true), ("add", false), ("add", true), ("reset", true)] {
    let mut desk = Desk::new().await;
    let (_, chat) = desk.wanted().await.unwrap();
    let (reached, then) = waits_for_ever(desk.folder.path());
    let program = stand_in(desk.folder.path(), word, &then, is_after);
    desk.again(Some(program)).await;
    let (worktrees, project) = (desk.worktrees.clone(), desk.named().to_owned());
    let making = tokio::spawn(async move {
      let given_up = CancellationToken::new();
      let make = worktrees.make_for_chat(chat, &project, &project, "winter", &given_up);
      make.await.map(drop)
    });
    is_there(&reached).await;
    making.abort();
    assert!(making.await.unwrap_err().is_cancelled());

    desk.again(None).await;
    desk.worktrees.forget_unmade().await.unwrap();
    desk.worktrees.finish().await;
    if matches!((word, is_after), ("update-ref", _) | ("add", false)) {
      desk.is_as_before();
    } else {
      assert!(desk.project.join(".simpleharness/worktrees/winter/.git").exists());
    }
    let left = desk.worktrees.of_chat(chat).await.unwrap();
    assert!(left.is_empty(), "{word} {is_after}: {left:?}");
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_of_an_agent_whose_deleting_a_crash_has_cut_off_is_gone_or_whole() {
  for is_after in [false, true] {
    let mut desk = Desk::new().await;
    let (_, chat) = desk.wanted().await.unwrap();
    let given_up = CancellationToken::new();
    let make = desk
      .worktrees
      .make_for_chat(chat, desk.named(), desk.named(), "winter", &given_up);
    let row = make.await.unwrap().row;
    let seen = desk.contents(row.id).await.seen;
    let (reached, then) = waits_for_ever(desk.folder.path());
    let program = stand_in(desk.folder.path(), "update-ref", &then, is_after);
    desk.again(Some(program)).await;
    let worktrees = desk.worktrees.clone();
    let removing = tokio::spawn(async move { worktrees.remove(row.id, &seen).await.map(drop) });
    is_there(&reached).await;
    removing.abort();
    assert!(removing.await.unwrap_err().is_cancelled());

    desk.again(None).await;
    desk.worktrees.forget_unmade().await.unwrap();
    desk.worktrees.finish().await;
    // The folder is cleared behind the back of whoever goes on.
    let is_gone = async {
      while !desk.left().is_empty() {
        sleep(Duration::from_millis(20)).await;
      }
    };
    timeout(Duration::from_secs(60), is_gone).await.expect("in time");
    desk.is_as_before();
    assert_eq!(desk.row(row.id).await.stage, Stage::Removed);
    assert_eq!(git(&desk.project, &["status", "--porcelain"]), "");
  }
}
