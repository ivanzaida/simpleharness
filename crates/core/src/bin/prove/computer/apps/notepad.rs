//! Notepad brings back the tabs of the last time, saved or not. So the agent would see what the person has written there, and
//! the person would find what the agent has.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use std::{env, fs, io};

use tokio::time::{Instant, sleep};

pub const ID: &str = "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App";

const PAUSE: Duration = Duration::from_millis(50);
const AT_REST: Duration = Duration::from_secs(1);
const LONGEST: Duration = Duration::from_secs(15);

const PACKAGE: &str = "Microsoft.WindowsNotepad_8wekyb3d8bbwe";

#[derive(Debug, Default)]
pub struct Kept(BTreeSet<PathBuf>);

impl Kept {
  pub fn now() -> Self {
    let packages = env::var_os("LOCALAPPDATA").map(|local| Path::new(&local).join("Packages"));
    let state = packages.map(|packages| packages.join(PACKAGE).join("LocalState"));
    state.map(|state| Self::of(&state)).unwrap_or_default()
  }

  pub fn of(state: &Path) -> Self {
    let folders = ["TabState", "WindowState"].map(|folder| fs::read_dir(state.join(folder)));
    let files = folders.into_iter().flatten().flatten().flatten();
    Self(files.map(|file| file.path()).collect())
  }

  /// Beside the file of a tab there are some that end with `.0.bin` and `.1.bin`, and those can stay when it is gone.
  pub fn tabs(&self) -> usize {
    let is_tab = |file: &&PathBuf| {
      let name = file.file_name().unwrap_or_default().to_string_lossy();
      let in_tabs = file.parent().is_some_and(|folder| folder.ends_with("TabState"));
      in_tabs && name.strip_suffix(".bin").is_some_and(|name| !name.contains('.'))
    };
    self.0.iter().filter(is_tab).count()
  }

  /// Notepad writes its tabs down only once its window is gone, and one that ran before can go on after that. So this waits until
  /// nothing new has come for a while. `None` if there was nothing.
  pub async fn take_away_what_is_new(
    &self,
    now: impl Fn() -> Self,
    make_folder: impl Fn() -> io::Result<PathBuf>,
  ) -> Option<io::Result<PathBuf>> {
    let ends = Instant::now() + LONGEST;
    let mut since = Instant::now();
    let mut last = BTreeSet::new();
    let mut folder = None;
    let mut failed = None;
    loop {
      let now = now();
      let new = self.new_in(&now);
      if new != last {
        (since, last) = (Instant::now(), new);
      }
      let is_over = Instant::now() >= ends;
      if since.elapsed() >= AT_REST || is_over {
        if last.is_empty() {
          break;
        }
        let to = match folder.take() {
          Some(folder) => Ok(folder),
          None => make_folder(),
        };
        failed = match to {
          Ok(to) => {
            let moved = self.move_what_is_new(&now, &to);
            folder = Some(to);
            moved.err()
          }
          Err(why) => Some(why),
        };
        if is_over {
          break;
        }
        since = Instant::now();
      }
      sleep(PAUSE).await;
    }
    failed.map(Err).or(folder.map(Ok))
  }

  fn new_in(&self, now: &Self) -> BTreeSet<(PathBuf, Option<(u64, SystemTime)>)> {
    let state = |file: &PathBuf| {
      let about = fs::metadata(file).ok()?;
      Some((about.len(), about.modified().ok()?))
    };
    now
      .0
      .difference(&self.0)
      .map(|file| (file.clone(), state(file)))
      .collect()
  }

  /// One of them can be a tab that the person has opened meanwhile, with a text that is saved nowhere else.
  fn move_what_is_new(&self, now: &Self, to: &Path) -> io::Result<()> {
    for new in now.0.difference(&self.0) {
      let [Some(folder), Some(name)] = [new.parent().and_then(Path::file_name), new.file_name()] else {
        continue;
      };
      let folder = to.join(folder);
      fs::create_dir_all(&folder)?;
      // It can be on another drive, so it cannot be renamed.
      fs::copy(new, folder.join(name))?;
      fs::remove_file(new)?;
    }
    Ok(())
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn prove_computer_leaves_the_tabs_of_notepad_as_they_were_and_loses_none_that_is_new() {
    let state = tempfile::tempdir().unwrap();
    let [tabs, windows] = ["TabState", "WindowState"].map(|folder| state.path().join(folder));
    assert_eq!(Kept::of(state.path()).tabs(), 0);
    fs::create_dir(&tabs).unwrap();
    fs::create_dir(&windows).unwrap();
    fs::write(tabs.join("a-1.0.bin"), "left").unwrap();
    let before = Kept::of(state.path());
    assert_eq!(before.tabs(), 0);
    assert!(before.new_in(&Kept::of(state.path())).is_empty());

    fs::write(tabs.join("b-2.bin"), "a tab").unwrap();
    fs::write(tabs.join("b-2.0.bin"), "its state").unwrap();
    fs::write(windows.join("c-3.0.bin"), "a window").unwrap();
    let after = Kept::of(state.path());
    assert_eq!(after.tabs(), 1);
    assert_eq!(before.new_in(&after).len(), 3);
    let moved = tempfile::tempdir().unwrap();
    before.move_what_is_new(&after, moved.path()).unwrap();
    assert_eq!(Kept::of(state.path()).0, before.0);
    assert_eq!(Kept::of(moved.path()).0.len(), 3);
    let read = |file: &str| fs::read_to_string(moved.path().join(file)).unwrap();
    assert_eq!(
      (&*read("TabState/b-2.bin"), &*read("WindowState/c-3.0.bin")),
      ("a tab", "a window")
    );
  }

  #[tokio::test]
  async fn prove_computer_takes_away_a_tab_that_notepad_writes_down_late_and_none_from_before() {
    let state = tempfile::tempdir().unwrap();
    let tabs = state.path().join("TabState");
    fs::create_dir(&tabs).unwrap();
    fs::write(tabs.join("theirs.bin"), "from before").unwrap();
    let results = tempfile::tempdir().unwrap();
    let to = results.path().join("notepad");
    let before = Kept::of(state.path());
    let take = || before.take_away_what_is_new(|| Kept::of(state.path()), || fs::create_dir(&to).map(|()| to.clone()));
    assert!(take().await.is_none());
    assert!(!to.exists());

    let writes = async {
      sleep(AT_REST / 2).await;
      fs::write(tabs.join("ours.bin"), "a t").unwrap();
      sleep(AT_REST / 2).await;
      fs::write(tabs.join("ours.bin"), "a tab").unwrap();
      sleep(AT_REST + AT_REST / 2).await;
      fs::write(tabs.join("ours.0.bin"), "its state").unwrap();
    };
    let (taken, ()) = tokio::join!(take(), writes);
    assert_eq!(taken.unwrap().unwrap(), to);
    assert_eq!(Kept::of(state.path()).0, before.0);
    assert_eq!(fs::read_to_string(tabs.join("theirs.bin")).unwrap(), "from before");
    let read = |file: &str| fs::read_to_string(to.join("TabState").join(file)).unwrap();
    assert_eq!((&*read("ours.bin"), &*read("ours.0.bin")), ("a tab", "its state"));
  }
}
