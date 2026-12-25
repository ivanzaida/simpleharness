use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use simpleharness_core::store::Store;
use simpleharness_core::worktrees::WorktreeError;
use simpleharness_core::worktrees::git::GitError;
use simpleharness_core::worktrees::table::{self, Row, Stage};
use simpleharness_link::worktree::{Obstacle, Stand, Worktrees as Possible};
use tokio::time::{sleep, timeout};
use tokio_util::sync::CancellationToken;

use super::possible;
use crate::support::repository::{Desk, commit, git, top, write};

const LONG: Duration = Duration::from_secs(60);

/// Stands before the real one. At the first call with `word` in it, it does `then`, and with `is_after` first what git does.
fn stand_in(desk: &Desk, word: &str, then: &str, is_after: bool) -> PathBuf {
  let file = desk.folder.path().join(format!("git-{word}-{is_after}.cmd"));
  let real = std::env::split_paths(&std::env::var_os("PATH").unwrap())
    .map(|folder| folder.join("git.exe"))
    .find(|git| git.is_file())
    .unwrap();
  let real = format!("\"{}\" %*", real.display());
  let before = if is_after { &*real } else { "rem" };
  let once = file.with_extension("once").display().to_string();
  let _ = fs::remove_file(&once);
  let script = format!(
    "@echo off\r\nsetlocal\r\nif exist \"{once}\" goto other\r\nset \"ALL=%*\"\r\necho \"%ALL:\"='%\" | findstr /C:\" {word}\" >nul || goto other\r\necho 1 > \"{once}\"\r\n{before}\r\n{then}\r\n:other\r\n{real}\r\n"
  );
  fs::write(&file, script).unwrap();
  file
}

fn waits_for_ever(desk: &Desk) -> (PathBuf, String) {
  let reached = desk.folder.path().join("reached");
  let _ = fs::remove_file(&reached);
  let then = format!("echo 1 > \"{}\"\r\nping -n 1000 127.0.0.1 >nul", reached.display());
  (reached, then)
}

async fn is_there(file: &Path) {
  let there = async {
    while !file.exists() {
      sleep(Duration::from_millis(10)).await;
    }
  };
  timeout(LONG, there).await.expect("git was not asked for it");
}

/// The program is killed, or the computer loses its power, at each call of git, before and after git has done it.
#[tokio::test(flavor = "multi_thread")]
async fn worktree_whose_making_a_crash_has_cut_off_leaves_nothing() {
  for word in ["for-each-ref", "update-ref", "add", "reset"] {
    for is_after in [false, true] {
      let mut desk = Desk::new().await;
      let (id, chat) = desk.wanted().await.unwrap();
      let (reached, then) = waits_for_ever(&desk);
      let git = stand_in(&desk, word, &then, is_after);
      desk.again(Some(git)).await;
      let worktrees = desk.worktrees.clone();
      let making = tokio::spawn(async move { worktrees.make(id, "One", chat, &CancellationToken::new()).await });
      is_there(&reached).await;
      making.abort();
      assert!(making.await.unwrap_err().is_cancelled());

      desk.again(None).await;
      desk.worktrees.finish().await;
      desk.is_as_before();
      assert_eq!(desk.row(id).await.stage, Stage::Wanted, "{word} {is_after}");
      let row = desk.makes(id, "One", chat).await.unwrap();
      assert_eq!(row.branch, "one", "{word} {is_after}");
      assert_eq!(git_status(&desk, &row), "");
    }
  }
}

fn git_status(_: &Desk, row: &Row) -> String {
  git(top(row), &["status", "--porcelain"])
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_whose_making_is_stopped_leaves_nothing() {
  for word in ["update-ref", "add", "reset"] {
    let mut desk = Desk::new().await;
    let (id, chat) = desk.wanted().await.unwrap();
    let (reached, then) = waits_for_ever(&desk);
    let git = stand_in(&desk, word, &then, true);
    desk.again(Some(git)).await;
    let given_up = CancellationToken::new();
    let making = desk.worktrees.make(id, "One", chat, &given_up);
    let stop = async {
      is_there(&reached).await;
      assert_eq!(desk.row(id).await.stage, Stage::Making);
      assert_eq!(desk.stand(id).await, Stand::NotMade);
      given_up.cancel();
    };
    let (made, ()) = timeout(LONG, async { tokio::join!(making, stop) }).await.unwrap();
    assert!(matches!(made, Err(WorktreeError::Git(GitError::Stopped))), "{made:?}");
    desk.is_as_before();
    assert_eq!(desk.row(id).await.stage, Stage::Wanted);
    desk.again(None).await;
    desk.makes(id, "One", chat).await.unwrap();
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_on_a_full_disk_is_none_at_all() {
  let mut desk = Desk::new().await;
  let (id, chat) = desk.wanted().await.unwrap();
  let then = "echo fatal: sha1 file 'index.lock' write error: No space left on device 1>&2\r\nexit /b 128";
  let git = stand_in(&desk, "reset", then, true);
  desk.again(Some(git)).await;
  let refused = desk.makes(id, "One", chat).await.unwrap_err();
  assert!(matches!(refused, WorktreeError::Git(GitError::DiskFull)), "{refused:?}");
  desk.is_as_before();

  // The same when one is made again: its branch is not one of ours to remove.
  desk.again(None).await;
  let row = desk.makes(id, "One", chat).await.unwrap();
  desk.remove(id).await.unwrap();
  git_branch(&desk, "one");
  let git = stand_in(&desk, "reset", then, true);
  desk.again(Some(git)).await;
  assert!(desk.restore(id).await.is_err());
  desk.again(None).await;
  assert_eq!(desk.restore(id).await.unwrap().top, row.top);
}

fn git_branch(desk: &Desk, name: &str) {
  git(&desk.project, &["branch", "--force", name, "main"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_without_git_says_so() {
  let mut desk = Desk::new().await;
  desk.again(Some(desk.folder.path().join("no-git.exe"))).await;
  let found = possible(&desk, &desk.project.clone()).await;
  assert!(
    matches!(found, Possible::Impossible(Obstacle::Fault { .. })),
    "{found:?}"
  );
}

async fn save(store: &Arc<Store>, row: Row) {
  store.write(move |change| table::save(change, &row)).await.unwrap();
}

/// What is on the disk and in the database after each step of removing, as the program would have left it.
#[tokio::test(flavor = "multi_thread")]
async fn worktree_whose_removing_a_crash_has_cut_off_is_whole_or_gone() {
  for step in 0..4 {
    let mut desk = Desk::new().await;
    let row = desk.make("One").await;
    let made = commit(top(&row), &[("one.txt", "1\n")]);
    write(top(&row), &[("new.txt", "1\n")]);
    let aside = top(&row).with_file_name(format!(".gone-{}", row.mark));
    let own = desk.project.join(".git/worktrees/one");
    let removing = Row {
      stage: Stage::Removing,
      aside: aside.to_str().unwrap().into(),
      last: made.clone(),
      ..row.clone()
    };
    save(&desk.store, removing).await;
    if step > 0 {
      fs::rename(top(&row), &aside).unwrap();
    }
    if step > 1 {
      fs::remove_file(own.join("HEAD")).unwrap();
      fs::remove_dir_all(aside.join("src")).unwrap();
    }
    if step > 2 {
      fs::remove_dir_all(&own).unwrap();
      fs::remove_dir_all(&aside).unwrap();
    }
    desk.again(None).await;
    desk.worktrees.finish().await;
    if step == 0 {
      let contents = desk.contents(row.id).await;
      assert_eq!(
        (contents.uncommitted.first, contents.unmerged),
        (vec!["new.txt".to_owned()], 1)
      );
      continue;
    }
    let gone = async {
      while !desk.left().is_empty() {
        sleep(Duration::from_millis(20)).await;
      }
    };
    assert!(timeout(LONG, gone).await.is_ok(), "{step}: {:?}", desk.left());
    assert_eq!(
      (desk.branches(), desk.stand(row.id).await),
      (vec!["main".into(), "one".into()], Stand::Gone)
    );
    let again = desk.restore(row.id).await.unwrap();
    assert_eq!(
      (again.top.clone(), git(top(&again), &["rev-parse", "HEAD"])),
      (row.top, made),
      "{step}"
    );
  }
}

/// Another program reads the new files at once, as scanners do, and what was not made cannot go yet.
#[tokio::test(flavor = "multi_thread")]
async fn worktree_that_cannot_be_taken_back_now_goes_with_the_next_start() {
  let mut desk = Desk::new().await;
  let (id, chat) = desk.wanted().await.unwrap();
  let git = stand_in(&desk, "reset", "echo fatal: no 1>&2\r\nexit /b 128", true);
  desk.again(Some(git)).await;
  let held = desk.project.join(".simpleharness/worktrees/one/a.txt");
  let making = desk.makes(id, "One", chat);
  let hold = async {
    is_there(&held).await;
    std::os::windows::fs::OpenOptionsExt::share_mode(fs::OpenOptions::new().read(true), 1).open(&held)
  };
  let (made, open) = tokio::join!(making, hold);
  let open = open.unwrap();
  assert!(made.is_err());
  assert_eq!(desk.row(id).await.stage, Stage::Wanted);
  drop(open);
  desk.again(None).await;
  let row = desk.makes(id, "One", chat).await.unwrap();
  desk.worktrees.finish().await;
  assert!(top(&row).join("a.txt").exists());
  assert_eq!(desk.contents(id).await.uncommitted.count, 0);
  let folders = fs::read_dir(desk.project.join(".simpleharness/worktrees")).unwrap();
  assert_eq!(folders.count(), 1);
}
