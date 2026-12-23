//! Where the programs of the agents find what one turn needs beside their command line: instructions, pictures, settings.
//! A sign-in can need something like that too.
//!
//! It is below the runner's data folder and not where Windows has its temporary files. A runner that is killed leaves it
//! behind, and only here the next one knows that nobody needs it any more.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

/// The folder that has one for each turn.
#[derive(Clone)]
pub struct Turns(PathBuf);

impl Turns {
  /// `data` is the runner's data folder.
  pub fn of(data: &Path) -> Self {
    Self(data.join("turns"))
  }

  pub fn path(&self) -> &Path {
    &self.0
  }

  /// Makes one for a turn, which goes with what is given back. Its name says nothing about anybody. Blocks.
  pub fn begin(&self) -> io::Result<TempDir> {
    fs::create_dir_all(&self.0)?;
    tempfile::Builder::new().prefix("turn-").tempdir_in(&self.0)
  }

  /// Removes what an earlier runner has left. Only for one that has the data folder for itself, and before its first turn.
  /// Blocks.
  pub fn sweep(&self) {
    let left = match fs::read_dir(&self.0) {
      Ok(left) => left,
      Err(error) if error.kind() == io::ErrorKind::NotFound => return,
      Err(error) => {
        tracing::warn!(%error, "what earlier turns have left cannot be looked through now");
        return;
      }
    };
    for entry in left.flatten() {
      // A link is not followed, here and further down.
      let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
      let removed = match is_folder {
        true => fs::remove_dir_all(entry.path()),
        false => fs::remove_file(entry.path()).or_else(|_| fs::remove_dir(entry.path())),
      };
      if let Err(error) = removed {
        tracing::warn!(%error, "something that an earlier turn has left is still there");
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use std::process::Command;

  use super::*;

  #[test]
  fn agent_folder_of_a_turn_goes_with_it() {
    let data = tempfile::tempdir().unwrap();
    // Not there before the first turn of all.
    let turns = Turns::of(&data.path().join("data"));
    let (one, other) = (turns.begin().unwrap(), turns.begin().unwrap());
    assert_ne!(one.path(), other.path());
    for folder in [one, other] {
      let path = folder.path().to_owned();
      assert_eq!(path.parent(), Some(turns.path()));
      fs::write(path.join("instructions.md"), "The rules.").unwrap();
      drop(folder);
      assert!(!path.exists());
    }
  }

  #[test]
  fn agent_folders_that_were_left_are_removed_and_nothing_else() {
    let data = tempfile::tempdir().unwrap();
    let turns = Turns::of(data.path());
    // There never was a turn.
    turns.sweep();
    assert!(!turns.path().exists());

    // As if the runner had been killed.
    let left = turns.begin().unwrap().keep();
    fs::create_dir(left.join("empty")).unwrap();
    fs::write(left.join("picture-1.png"), "a picture").unwrap();
    fs::write(turns.path().join("a file"), "").unwrap();
    // Somebody has put links there.
    let elsewhere = data.path().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    fs::write(elsewhere.join("kept.txt"), "").unwrap();
    for link in [turns.path().join("link"), left.join("link")] {
      let made = Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&link)
        .arg(&elsewhere)
        .output();
      assert!(made.unwrap().status.success());
    }
    turns.sweep();
    assert_eq!(fs::read_dir(turns.path()).unwrap().count(), 0);
    assert!(elsewhere.join("kept.txt").exists());
  }
}
