use std::fs;
use std::path::PathBuf;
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
use crate::support::files::nobody_changes;
use crate::support::program::here;
use crate::support::repository::{Desk, commit, fails, git, is_there, stand_in, top, waits_for_ever, write};

const LONG: Duration = Duration::from_secs(60);

/// The program is killed, or the computer loses its power, at each call of git, before and after git has done it.
#[tokio::test(flavor = "multi_thread")]
async fn worktree_whose_making_a_crash_has_cut_off_leaves_nothing() {
  for word in ["for-each-ref", "update-ref", "add", "reset"] {
    for is_after in [false, true] {
      let mut desk = Desk::new().await;
      let (id, chat) = desk.wanted().await.unwrap();
      let (reached, then) = waits_for_ever(desk.folder.path());
      let git = stand_in(desk.folder.path(), word, &then, is_after);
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
    // No branch has the commit from which it begins.
    git(&desk.project, &["checkout", "--quiet", "--detach"]);
    commit(&desk.project, &[("a.txt", "two\n")]);
    let (id, chat) = desk.wanted().await.unwrap();
    let (reached, then) = waits_for_ever(desk.folder.path());
    let git = stand_in(desk.folder.path(), word, &then, true);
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
  let then = &fails("sha1 file 'index.lock' write error: No space left on device");
  let full = stand_in(desk.folder.path(), "reset", then, true);
  desk.again(Some(full)).await;
  let refused = desk.makes(id, "One", chat).await.unwrap_err();
  assert!(matches!(refused, WorktreeError::Git(GitError::DiskFull)), "{refused:?}");
  desk.is_as_before();

  // The same when one is made again, whether its branch is there, is gone or is in use where somebody has moved it to.
  desk.again(None).await;
  let row = desk.makes(id, "One", chat).await.unwrap();
  let made = commit(top(&row), &[("one.txt", "1\n")]);
  let moved = desk.folder.path().join("moved");
  for (is_moved, branches, name) in [
    (false, &["main", "one"][..], "one"),
    (false, &["main"], "one"),
    (true, &["main", "one"], "one-2"),
  ] {
    desk.contents(id).await;
    match is_moved {
      true => _ = git(&desk.project, &["worktree", "move", &row.top, moved.to_str().unwrap()]),
      false => _ = desk.remove(id).await.unwrap(),
    }
    if branches.len() == 1 {
      git(&desk.project, &["branch", "--quiet", "--delete", "--force", "one"]);
    }
    for _ in 0..2 {
      let full = stand_in(desk.folder.path(), "reset", then, true);
      desk.again(Some(full)).await;
      assert!(desk.restore(id).await.is_err());
      let expected = if is_moved { Stage::Made } else { Stage::Removed };
      assert_eq!(desk.row(id).await.stage, expected, "{is_moved}");
      assert_eq!(desk.branches(), branches);
    }
    desk.again(None).await;
    let again = desk.restore(id).await.unwrap();
    assert_eq!(
      (&*again.branch, git(top(&again), &["rev-parse", "HEAD"])),
      (name, made.clone())
    );
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_whose_making_was_cut_off_goes_also_without_its_project() {
  for is_folder_gone in [true, false] {
    let mut desk = Desk::new().await;
    let (id, chat) = desk.wanted().await.unwrap();
    let (reached, then) = waits_for_ever(desk.folder.path());
    let git = stand_in(desk.folder.path(), "add", &then, true);
    desk.again(Some(git)).await;
    let worktrees = desk.worktrees.clone();
    let making = tokio::spawn(async move { worktrees.make(id, "One", chat, &CancellationToken::new()).await });
    is_there(&reached).await;
    making.abort();
    assert!(making.await.unwrap_err().is_cancelled());
    let gone = match is_folder_gone {
      true => desk.project.clone(),
      false => desk.project.join(".git"),
    };
    fs::rename(gone, desk.folder.path().join("elsewhere")).unwrap();
    desk.again(None).await;
    desk.worktrees.finish().await;
    assert_eq!(desk.row(id).await.stage, Stage::Making);
    assert_eq!(desk.worktrees.remove(id, "").await.unwrap(), Vec::<String>::new());
    assert_eq!(desk.row(id).await.stage, Stage::Wanted);
  }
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

async fn is_cut_off(desk: &mut Desk, word: &str, is_after: bool) -> (u64, u64, PathBuf) {
  let (id, chat) = desk.wanted().await.unwrap();
  let (reached, then) = waits_for_ever(desk.folder.path());
  let git = stand_in(desk.folder.path(), word, &then, is_after);
  desk.again(Some(git)).await;
  let worktrees = desk.worktrees.clone();
  let making = tokio::spawn(async move { worktrees.make(id, "One", chat, &CancellationToken::new()).await });
  is_there(&reached).await;
  making.abort();
  assert!(making.await.unwrap_err().is_cancelled());
  (id, chat, PathBuf::from(desk.row(id).await.top))
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_that_somebody_has_made_in_place_of_a_half_made_one_stays() {
  for (word, is_after) in [("update-ref", true), ("add", true), ("reset", false), ("reset", true)] {
    for arguments in [&["-b", "theirs"][..], &["--detach"], &["--no-checkout", "-b", "theirs"]] {
      let mut desk = Desk::new().await;
      let (id, chat, folder) = is_cut_off(&mut desk, word, is_after).await;
      fs::remove_dir_all(&folder).unwrap();
      git(&desk.project, &["worktree", "prune"]);
      let add = [&["worktree", "add", "--quiet"], arguments, &[folder.to_str().unwrap()]].concat();
      git(&desk.project, &add);
      let has_files = !arguments.contains(&"--no-checkout");
      if has_files {
        write(&folder, &[("a.txt", "theirs\n"), ("new.txt", "1\n")]);
      }

      desk.again(None).await;
      desk.worktrees.finish().await;
      let about = format!("{word} {is_after} {arguments:?}");
      assert_eq!(desk.row(id).await.stage, Stage::Wanted, "{about}");
      let listed = git(&desk.project, &["worktree", "list", "--porcelain"]);
      assert_eq!(listed.matches("worktree ").count(), 2, "{about}: {listed}");
      if has_files {
        assert_eq!(
          git(&folder, &["status", "--porcelain"]),
          " M a.txt\n?? new.txt",
          "{about}"
        );
      }
      let row = desk.makes(id, "One", chat).await.unwrap();
      assert_ne!(top(&row), folder, "{about}");
    }
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_that_was_half_made_stays_if_somebody_has_worked_in_it() {
  for (word, is_after) in [("reset", false), ("reset", true)] {
    for (name, text) in [("a.txt", "theirs\n"), ("new.txt", "1\n"), (".env", "KEY=1\n")] {
      let mut desk = Desk::new().await;
      let (id, chat, folder) = is_cut_off(&mut desk, word, is_after).await;
      write(&folder, &[(name, text)]);
      desk.again(None).await;
      desk.worktrees.finish().await;
      assert_eq!(
        fs::read_to_string(folder.join(name)).unwrap(),
        text,
        "{word} {is_after}"
      );
      git(&folder, &["status"]);
      assert_ne!(top(&desk.makes(id, "One", chat).await.unwrap()), folder);
    }
  }
  let mut desk = Desk::new().await;
  let (_, _, folder) = is_cut_off(&mut desk, "reset", true).await;
  let made = commit(&folder, &[("a.txt", "theirs\n")]);
  desk.again(None).await;
  desk.worktrees.finish().await;
  assert_eq!(git(&folder, &["rev-parse", "HEAD"]), made);
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_that_was_restored_by_half_keeps_what_somebody_did_there() {
  let mut desk = Desk::new().await;
  let row = desk.make("One").await;
  commit(top(&row), &[("one.txt", "1\n")]);
  desk.remove(row.id).await.unwrap();
  let (reached, then) = waits_for_ever(desk.folder.path());
  let program = stand_in(desk.folder.path(), "reset", &then, true);
  desk.again(Some(program)).await;
  let worktrees = desk.worktrees.clone();
  let restoring = tokio::spawn(async move { worktrees.restore(row.id, &CancellationToken::new()).await });
  is_there(&reached).await;
  restoring.abort();
  assert!(restoring.await.unwrap_err().is_cancelled());
  let folder = PathBuf::from(desk.row(row.id).await.top);
  write(&folder, &[("new.txt", "1\n")]);

  desk.again(None).await;
  desk.worktrees.finish().await;
  assert_eq!(desk.row(row.id).await.stage, Stage::Removed);
  let again = desk.restore(row.id).await.unwrap();
  assert_ne!(top(&again), folder);
  assert_eq!(git(&folder, &["status", "--porcelain"]), "?? new.txt");
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_with_files_that_git_had_only_begun_to_write_leaves_nothing() {
  let mut desk = Desk::new().await;
  let (_, _, folder) = is_cut_off(&mut desk, "reset", false).await;
  write(&folder, &[("a.txt", "one\n"), ("src/csv.rs", "")]);
  fs::write(desk.project.join(".git/worktrees/one/index.lock"), "").unwrap();
  desk.again(None).await;
  desk.worktrees.finish().await;
  desk.is_as_before();
}

/// Another program reads the new files at once, as scanners do, and what was not made cannot go yet.
#[tokio::test(flavor = "multi_thread")]
async fn worktree_that_cannot_be_taken_back_now_goes_with_the_next_start() {
  let mut desk = Desk::new().await;
  let (id, chat) = desk.wanted().await.unwrap();
  let go = desk.folder.path().join("go");
  // On Windows its programs take long enough for the file to be seen.
  let until_held = format!("until [ -e '{}' ]; do sleep 0.02; done\n{}", go.display(), fails("no"));
  let git = stand_in(desk.folder.path(), "reset", here(&fails("no"), &until_held), true);
  desk.again(Some(git)).await;
  let held = desk.project.join(".simpleharness/worktrees/one/a.txt");
  let making = desk.makes(id, "One", chat);
  let hold = async {
    is_there(&held).await;
    let open = nobody_changes(&held);
    fs::write(&go, "").unwrap();
    open
  };
  let (made, open) = tokio::join!(making, hold);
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
