//! All of it blocks.

use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use super::git::GitError;
use crate::tools::path::{is_volume_in_a_folder, plain};

const PLACE: [&str; 2] = [".simpleharness", "worktrees"];
/// With a slash in its middle a pattern would else count only from the top of the repository on, and a project can be
/// further down.
const PATTERN: &str = "**/.simpleharness/worktrees/";
/// Scanners and indexers hold what is new for a moment, and a program that was ended just now what it had open.
const TRIES: u32 = 40;
const PAUSE: Duration = Duration::from_millis(50);

pub fn is_link(path: &Path) -> bool {
  path
    .symlink_metadata()
    .is_ok_and(|found| found.file_type().is_symlink())
}

pub fn is_place(folder: &Path) -> bool {
  folder.ends_with(PathBuf::from_iter(PLACE))
}

/// Through no link, for what we make there we also remove.
pub fn place(project: &Path) -> Result<PathBuf, GitError> {
  let mut place = project.canonicalize()?;
  for name in PLACE {
    place.push(name);
    match fs::create_dir(&place) {
      Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error.into()),
      _ => {}
    }
    if is_link(&place) || !place.is_dir() {
      return Err(GitError::fault(format!("`{}` is no folder of its own", plain(&place))));
    }
  }
  Ok(plain(&place).into())
}

/// Of two who want it at the same moment one gets it.
pub fn reserve(place: &Path, name: &str) -> Result<Option<PathBuf>, GitError> {
  let folder = place.join(name);
  match fs::create_dir(&folder) {
    Ok(()) => Ok(Some(folder)),
    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(None),
    Err(error) => Err(error.into()),
  }
}

pub fn leave_out(common: &Path) -> Result<(), GitError> {
  let folder = common.join("info");
  let file = folder.join("exclude");
  if is_link(&folder) || is_link(&file) {
    return Err(GitError::fault(format!("`{}` is a link", file.display())));
  }
  fs::create_dir_all(&folder)?;
  let mut open = OpenOptions::new().read(true).append(true).create(true).open(&file)?;
  let mut there = Vec::new();
  open.read_to_end(&mut there)?;
  let mut lines = there.split(|byte| *byte == b'\n');
  if lines.any(|line| line.trim_ascii_end() == PATTERN.as_bytes()) {
    return Ok(());
  }
  let ends = if there.is_empty() || there.ends_with(b"\n") {
    ""
  } else {
    "\n"
  };
  open.write_all(format!("{ends}{PATTERN}\n").as_bytes())?;
  Ok(())
}

/// All or nothing: Windows renames no folder in which somebody has something open. So nobody loses a half.
pub fn set_aside(top: &Path, aside: &Path) -> io::Result<()> {
  patiently(|| fs::rename(verbatim(top), verbatim(aside)))
}

/// What a link in it leads to stays. A folder that is a link itself is not looked into either.
pub fn clear(folder: &Path) -> io::Result<()> {
  let folder = verbatim(folder);
  patiently(|| {
    let removed = match is_folder(&folder) {
      true => fs::remove_dir_all(&folder),
      false => fs::remove_dir(&folder).or_else(|_| fs::remove_file(&folder)),
    };
    match folder.symlink_metadata() {
      Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
      _ => removed.and(Err(io::ErrorKind::DirectoryNotEmpty.into())),
    }
  })
}

/// So that what is deeper than 260 letters goes as well.
fn verbatim(path: &Path) -> PathBuf {
  let above = path.parent().and_then(|above| above.canonicalize().ok());
  match (above, path.file_name()) {
    (Some(above), Some(name)) => above.join(name),
    _ => path.into(),
  }
}

/// Not if it is a link.
pub fn is_folder(path: &Path) -> bool {
  path.symlink_metadata().is_ok_and(|found| found.is_dir())
}

pub fn is_through_a_link(path: &Path) -> bool {
  is_through(path, |around| is_link(around) && !is_volume_in_a_folder(around))
}

/// From the drive on: a look at what is below a link would already ask the server that it leads to, with the sign-in of the person.
fn is_through(path: &Path, is_link: impl Fn(&Path) -> bool) -> bool {
  let mut outward: Vec<_> = path.ancestors().collect();
  outward.reverse();
  let mut below_the_drive = outward.into_iter().skip(1);
  below_the_drive.any(is_link)
}

/// Not if a folder above it has become a link either.
pub fn is_itself(path: &Path) -> bool {
  if is_through_a_link(path) {
    return false;
  }
  let real = path.canonicalize().map(|real| plain(&real).to_lowercase());
  is_folder(path) && real.is_ok_and(|real| real == path.to_string_lossy().to_lowercase())
}

fn patiently(mut act: impl FnMut() -> io::Result<()>) -> io::Result<()> {
  for _ in 0..TRIES {
    match act() {
      Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(error),
      Err(_) => thread::sleep(PAUSE),
      Ok(()) => return Ok(()),
    }
  }
  act()
}

#[cfg(test)]
mod tests {
  use std::cell::RefCell;

  use super::*;

  #[test]
  fn worktree_below_a_link_is_never_looked_at() {
    let link: PathBuf = ["/", "code", "app"].iter().collect();
    for top in [
      link.clone(),
      link.join(".simpleharness").join("worktrees").join("winter"),
    ] {
      let looked_at = RefCell::new(Vec::new());
      let is_link = |around: &Path| {
        looked_at.borrow_mut().push(around.to_owned());
        around == link
      };
      assert!(is_through(&top, is_link));
      assert_eq!(looked_at.into_inner(), [link.parent().unwrap(), &link]);
    }
  }
}
