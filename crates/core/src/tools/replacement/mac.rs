//! No program can keep another one from writing here. So what the old file holds is looked at once more right before the new
//! one takes its place, and every step refuses a path that has a link in it by then.

use std::ffi::{CString, c_int, c_uint};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::ptr;

use tempfile::TempPath;

use super::make_as;
use crate::tools::log::hash;
use crate::tools::path::open_real;

/// These two are in no crate that we have.
const RENAME_NOFOLLOW_ANY: c_uint = 0x10;
const AT_SYMLINK_NOFOLLOW_ANY: c_int = 0x800;

/// A rename asks only for the right to change the folder, and would replace a file that nobody may write to.
pub fn open_to_replace(file: &Path) -> io::Result<File> {
  open_real(file, OpenOptions::new().read(true).write(true))
}

pub fn open_folder(folder: &Path) -> io::Result<File> {
  let flags = libc::O_NOFOLLOW_ANY | libc::O_DIRECTORY;
  OpenOptions::new().read(true).custom_flags(flags).open(folder)
}

pub fn still_is(opened: &File, path: &Path, before: &str) -> bool {
  let read = || {
    let mut opened = opened;
    let mut contents = Vec::new();
    opened.rewind()?;
    opened.read_to_end(&mut contents).map(|_| contents)
  };
  is_at(opened, path).unwrap_or(false) && read().is_ok_and(|contents| hash(&contents) == before)
}

/// Not by the path that the system has for what is open: of a file with two names it can tell the other one.
fn is_at(opened: &File, path: &Path) -> io::Result<bool> {
  let name = with_zero(path)?;
  // SAFETY: it is made of numbers only, for which zero is a value.
  let mut found: libc::stat = unsafe { std::mem::zeroed() };
  // SAFETY: the name ends with a zero, and `found` is what the call fills.
  done(unsafe { libc::fstatat(libc::AT_FDCWD, name.as_ptr(), &mut found, AT_SYMLINK_NOFOLLOW_ANY) })?;
  let opened = opened.metadata()?;
  Ok(found.st_ino == opened.ino() && i64::from(found.st_dev).cast_unsigned() == opened.dev())
}

pub fn move_to_free(from: &Path, to: &Path) -> io::Result<()> {
  let moved = rename(from, to, libc::RENAME_EXCL);
  match moved {
    // Some disks, exFAT among them, can only replace. A second name is refused if the place is taken.
    Err(error) if matches!(error.raw_os_error(), Some(libc::ENOTSUP | libc::EINVAL)) => {
      if fs::hard_link(from, to).is_ok() {
        return remove_file(from);
      }
      match to.symlink_metadata() {
        Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
        Err(_) => replace(from, to),
      }
    }
    moved => moved,
  }
}

pub fn replace(from: &Path, to: &Path) -> io::Result<()> {
  rename(from, to, 0)
}

fn rename(from: &Path, to: &Path, how: c_uint) -> io::Result<()> {
  let (from, to) = (with_zero(from)?, with_zero(to)?);
  // SAFETY: both end with a zero and outlive the call.
  done(unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), how | RENAME_NOFOLLOW_ANY) })
}

pub fn remove_file(file: &Path) -> io::Result<()> {
  remove(file, 0)
}

/// `above` is the open folder that it is in: to make one by its whole path would follow a link that has come there since.
pub fn make_folder(above: &File, folder: &Path) -> io::Result<()> {
  let name = with_zero(folder.file_name().unwrap_or_default().as_ref())?;
  // SAFETY: the folder is open, and the name ends with a zero.
  done(unsafe { libc::mkdirat(above.as_raw_fd(), name.as_ptr(), 0o777) })
}

pub fn remove_folder(folder: &Path) -> io::Result<()> {
  remove(folder, libc::AT_REMOVEDIR)
}

fn remove(path: &Path, how: c_int) -> io::Result<()> {
  let path = with_zero(path)?;
  // SAFETY: the path ends with a zero and outlives the call.
  done(unsafe { libc::unlinkat(libc::AT_FDCWD, path.as_ptr(), how | AT_SYMLINK_NOFOLLOW_ANY) })
}

/// Only a second one of ours is kept out: it would write over our lines.
pub fn open_alone(file: &Path, options: &mut OpenOptions) -> io::Result<File> {
  let file = options.open(file)?;
  file.try_lock()?;
  Ok(file)
}

/// Another program has it open and lets nobody else in, which here only our own do.
pub fn is_held(error: &io::Error) -> bool {
  error.kind() == io::ErrorKind::WouldBlock
}

/// `name` has to be beside the place it is for: only on the same disk can one move put it there.
pub fn write_beside(name: &Path, like: Option<&Path>, contents: &[u8]) -> io::Result<TempPath> {
  // Nobody else may read it until it has the rights of the old file.
  let mode = if like.is_some() { 0o600 } else { 0o666 };
  let mut new = make_as(name, |path| {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true).mode(mode);
    options.custom_flags(libc::O_NOFOLLOW_ANY).open(path)
  })?;
  if let Some(like) = like {
    let old = open_real(like, OpenOptions::new().read(true))?;
    take_along(old.as_raw_fd(), new.as_file().as_raw_fd())?;
    has_rights(new.as_file(), &old)?;
  }
  new.as_file_mut().write_all(contents)?;
  // Otherwise a power cut after the move could leave a file without its contents.
  new.as_file().sync_all()?;
  Ok(new.into_temp_path())
}

/// The rights, the times, the marks of the Finder and all else but the contents.
fn take_along(from: RawFd, to: RawFd) -> io::Result<()> {
  // SAFETY: both are open, and without a state the system makes one of its own.
  done(unsafe { libc::fcopyfile(from, to, ptr::null_mut(), libc::COPYFILE_METADATA) })
}

/// The system does not say if the new file could not be given to the owner of the old one.
fn has_rights(new: &File, old: &File) -> io::Result<()> {
  let [new, old] = [new.metadata()?, old.metadata()?];
  let rights = |file: &fs::Metadata| (file.mode(), file.uid(), file.gid());
  match rights(&new) == rights(&old) {
    true => Ok(()),
    false => Err(io::Error::other("it has access rights that a new file cannot be given")),
  }
}

fn with_zero(path: &Path) -> io::Result<CString> {
  Ok(CString::new(path.as_os_str().as_bytes())?)
}

fn done(answer: c_int) -> io::Result<()> {
  match answer {
    0 => Ok(()),
    _ => Err(io::Error::last_os_error()),
  }
}

#[cfg(test)]
mod tests {
  use std::os::unix::fs::{PermissionsExt, symlink};
  use std::process::Command;

  use super::*;

  #[test]
  fn edit_takes_the_rights_and_marks_of_the_old_file_along() {
    let place = tempfile::tempdir().unwrap();
    let top = place.path().canonicalize().unwrap();
    let (old, new) = (top.join("a.sh"), top.join("new"));
    fs::write(&old, "old").unwrap();
    fs::set_permissions(&old, fs::Permissions::from_mode(0o750)).unwrap();
    let marked = Command::new("xattr")
      .args(["-w", "of.a.test", "kept"])
      .arg(&old)
      .status();
    assert!(marked.unwrap().success());
    let made = write_beside(&new, Some(&old), b"new").unwrap();
    replace(&made, &old).unwrap();
    assert_eq!(fs::read_to_string(&old).unwrap(), "new");
    assert_eq!(fs::metadata(&old).unwrap().mode() & 0o777, 0o750);
    let mark = Command::new("xattr")
      .args(["-p", "of.a.test"])
      .arg(&old)
      .output()
      .unwrap();
    assert_eq!(String::from_utf8_lossy(&mark.stdout).trim(), "kept");
    drop(made);

    fs::set_permissions(&old, fs::Permissions::from_mode(0o444)).unwrap();
    assert_eq!(
      open_to_replace(&old).unwrap_err().kind(),
      io::ErrorKind::PermissionDenied
    );
  }

  #[test]
  fn edit_goes_through_no_link_that_has_come_since() {
    let place = tempfile::tempdir().unwrap();
    let top = place.path().canonicalize().unwrap();
    let (folder, link) = (top.join("folder"), top.join("link"));
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("a"), "a").unwrap();
    fs::write(top.join("b"), "b").unwrap();
    symlink(&folder, &link).unwrap();
    let is_refused = |done: io::Result<()>| assert_eq!(done.unwrap_err().raw_os_error(), Some(libc::ELOOP));
    is_refused(open_to_replace(&link.join("a")).map(drop));
    is_refused(replace(&top.join("b"), &link.join("a")));
    is_refused(move_to_free(&top.join("b"), &link.join("c")));
    is_refused(remove_file(&link.join("a")));
    is_refused(remove_folder(&link.join("a")));
    is_refused(write_beside(&link.join("c"), None, b"c").map(drop));
    assert!(open_folder(&link).is_err());
    let taken = move_to_free(&top.join("b"), &folder.join("a")).unwrap_err();
    assert_eq!(taken.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read_to_string(folder.join("a")).unwrap(), "a");
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
  }

  #[test]
  fn edit_sees_that_a_file_was_written_or_replaced_since() {
    let place = tempfile::tempdir().unwrap();
    let top = place.path().canonicalize().unwrap();
    let (file, other) = (top.join("a"), top.join("b"));
    fs::write(&file, "one").unwrap();
    let opened = open_to_replace(&file).unwrap();
    let before = hash(b"one");
    // With a second name it is still the same.
    fs::hard_link(&file, &other).unwrap();
    assert!(still_is(&opened, &file, &before));
    fs::write(&file, "two").unwrap();
    assert!(!still_is(&opened, &file, &before));
    fs::write(&file, "one").unwrap();
    assert!(still_is(&opened, &file, &before));
    fs::remove_file(&other).unwrap();
    fs::write(&other, "one").unwrap();
    fs::rename(&other, &file).unwrap();
    assert!(!still_is(&opened, &file, &before));
  }
}
