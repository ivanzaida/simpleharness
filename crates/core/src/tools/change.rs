//! Changes to files, all of a call's at once or none of them.

use super::log::Change;
use super::path::Place;
use super::replacement::{Checked, Replacement};
use super::text::Text;

/// What a call would make of one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChange {
  pub place: Place,
  /// What it is now. `None` where there is no file.
  pub before: Option<Text>,
  /// What it will be, whole. `None` to delete it. A file that moves is two changes: one is deleted, one is new.
  pub after: Option<Text>,
}

impl FileChange {
  /// For the log.
  pub fn record(&self) -> Change {
    let hash = |text: &Option<Text>| text.as_ref().map(|text| text.hash.clone());
    Change {
      path: self.place.shown.clone(),
      before: hash(&self.before),
      after: hash(&self.after),
    }
  }
}

/// Changes that are ready: the new files are written beside the old ones, and until this is dropped no other program
/// can write into the old ones. Dropping it changes nothing.
pub struct Ready(Vec<Checked>);

impl Ready {
  /// Looks whether every file still is what the change says it was. The error is for the model.
  pub fn make(changes: &[FileChange]) -> Result<Self, String> {
    let ready = |change: &FileChange| {
      let (Some(before), Some(after)) = (&change.before, &change.after) else {
        return Err(format!(
          "`{}` can only be changed, not made or deleted.",
          change.place.shown
        ));
      };
      Replacement::prepare(&change.place, &before.hash, after.whole.as_bytes())?.check()
    };
    Ok(Self(changes.iter().map(ready).collect::<Result<_, _>>()?))
  }

  /// Puts them in place, the one step that changes something. The error is for the model.
  pub fn put(self) -> Result<(), String> {
    self.0.into_iter().try_for_each(Checked::put)
  }
}

#[cfg(test)]
mod tests {
  use std::fs;
  use std::path::{Path, PathBuf};

  use super::*;
  use crate::tools::path::Workspace;

  /// In the folder `app`, "one" in `src/a.txt` is about to become "1".
  struct Halfway {
    change: FileChange,
    folder: tempfile::TempDir,
  }

  impl Halfway {
    fn new() -> Self {
      let folder = tempfile::tempdir().unwrap();
      fs::create_dir_all(folder.path().join("app/src")).unwrap();
      fs::write(folder.path().join("app/src/a.txt"), "one").unwrap();
      let workspace = Workspace::open(&folder.path().join("app"), &[]).unwrap();
      let place = workspace.find("src/a.txt").unwrap();
      let change = FileChange {
        before: Some(Text::open(&place).unwrap()),
        after: Some(Text::new("1".into())),
        place,
      };
      Self { change, folder }
    }

    fn src(&self) -> PathBuf {
      self.folder.path().join("app").join("src")
    }

    fn is_refused(&self) {
      let refusal = Ready::make(std::slice::from_ref(&self.change)).err().unwrap();
      assert_eq!(
        refusal,
        "`src/a.txt` has changed since you read it. Read it again, then edit it."
      );
    }
  }

  fn count(folder: &Path) -> usize {
    fs::read_dir(folder).unwrap().count()
  }

  #[test]
  fn change_leaves_a_file_that_was_saved_in_between() {
    let halfway = Halfway::new();
    let file = halfway.src().join("a.txt");
    fs::write(&file, "one, saved by a person").unwrap();
    halfway.is_refused();
    assert_eq!(fs::read_to_string(&file).unwrap(), "one, saved by a person");
    assert_eq!(count(&halfway.src()), 1);

    let halfway = Halfway::new();
    fs::remove_file(halfway.src().join("a.txt")).unwrap();
    halfway.is_refused();
    assert_eq!(count(&halfway.src()), 0);
  }

  #[test]
  fn change_keeps_others_from_saving_between_the_look_and_the_move() {
    let halfway = Halfway::new();
    let file = halfway.src().join("a.txt");
    let ready = Ready::make(std::slice::from_ref(&halfway.change)).unwrap();
    assert!(fs::write(&file, "one, saved by a person").is_err());
    ready.put().unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "1");
    fs::write(&file, "saved by a person").unwrap();
  }

  #[test]
  fn change_does_not_follow_a_folder_that_became_a_link_in_between() {
    let halfway = Halfway::new();
    let outside = halfway.folder.path().join("outside");
    fs::rename(halfway.src(), &outside).unwrap();
    let made = std::process::Command::new("cmd")
      .args(["/c", "mklink", "/J"])
      .args([&halfway.src(), &outside])
      .output();
    assert!(made.unwrap().status.success());
    halfway.is_refused();
    assert_eq!(fs::read_to_string(outside.join("a.txt")).unwrap(), "one");
  }
}
