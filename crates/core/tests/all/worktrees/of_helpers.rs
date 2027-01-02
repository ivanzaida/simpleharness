use std::time::Duration;

use simpleharness_link::worktree::Names;
use tokio::time::sleep;

use crate::support::files::native;
use crate::support::repository::{Desk, commit, fails, git, stand_in, top, waits_for_ever, write};

const LONG: Duration = Duration::from_secs(60);

#[tokio::test(flavor = "multi_thread")]
async fn worktree_of_a_helper_begins_where_its_agent_is_and_says_what_is_left_in_it() {
  let desk = Desk::new().await;
  let of_chat = desk.make("Chat").await;
  let head = commit(top(&of_chat), &[("b.txt", "of the chat\n")]);
  let (_, chat) = desk.wanted().await.unwrap();
  let folder = of_chat.shown().folder;
  let wanted = desk.worktrees.wanted_beside(desk.named(), &folder).await.unwrap();
  let id = desk.worktrees.give_to_helper(chat, 1, wanted).await.unwrap();
  assert!(desk.worktrees.is_to_be_made(id).await.unwrap());
  assert_eq!(desk.worktrees.left_or_unknown(id, sleep(LONG)).await, None);

  let row = desk.makes(id, "winter", chat).await.unwrap();
  let own = desk.project.join(native(".simpleharness/worktrees/winter"));
  assert_eq!((top(&row), &*row.began), (&*own, &*head));
  let left = desk.worktrees.left_or_unknown(id, sleep(LONG)).await.unwrap();
  assert_eq!(
    (left.is_unknown, left.commits, left.uncommitted.count),
    (false, Names::default(), 0)
  );

  for number in 1..=12 {
    commit(&own, &[("a.txt", &format!("{number}\n"))]);
  }
  write(&own, &[("left.txt", "x")]);
  let left = desk.worktrees.left_or_unknown(id, sleep(LONG)).await.unwrap();
  assert_eq!(left.branch.as_deref(), Some("winter"));
  assert_eq!(
    (left.commits.count, left.unmerged, left.commits.first.len()),
    (12, 12, 10)
  );
  let newest = git(&own, &["log", "-1", "--format=%h %s"]);
  assert_eq!(left.commits.first[0], newest);
  assert_eq!(left.uncommitted.first, ["left.txt"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_of_a_helper_is_named_also_if_git_never_answers() {
  let mut desk = Desk::new().await;
  let row = desk.make("winter").await;
  for (then, patience) in [
    (waits_for_ever(desk.folder.path()).1, Duration::from_millis(200)),
    (fails("no"), LONG),
  ] {
    // Windows can still have the program of the one before open when it has only just been ended.
    let folder = tempfile::tempdir().unwrap();
    let git = stand_in(folder.path(), "status", &then, false);
    desk.again(Some(git)).await;
    let left = desk.worktrees.left_or_unknown(row.id, sleep(patience)).await.unwrap();
    assert!(left.is_unknown, "{left:?}");
    assert_eq!((left.folder, left.branch), (row.shown().folder, Some("winter".into())));
  }
}
