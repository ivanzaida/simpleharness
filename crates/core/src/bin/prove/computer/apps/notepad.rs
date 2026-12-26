//! Notepad brings back the tabs of the last time, saved or not. So the agent would see what the person has written there, and
//! the person would find what the agent has.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

pub const ID: &str = "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App";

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

  pub fn has_all_of(&self, now: &Self) -> bool {
    now.0.is_subset(&self.0)
  }

  /// One of them can be a tab that the person has opened meanwhile, with a text that is saved nowhere else.
  pub fn move_what_is_new(&self, now: &Self, to: &Path) -> io::Result<()> {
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
    assert!(before.has_all_of(&Kept::of(state.path())));

    fs::write(tabs.join("b-2.bin"), "a tab").unwrap();
    fs::write(tabs.join("b-2.0.bin"), "its state").unwrap();
    fs::write(windows.join("c-3.0.bin"), "a window").unwrap();
    let after = Kept::of(state.path());
    assert_eq!(after.tabs(), 1);
    assert!(!before.has_all_of(&after));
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
}
