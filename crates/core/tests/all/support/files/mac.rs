use std::ffi::CString;
use std::fs::{self, File, OpenOptions, Permissions};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

pub struct Held {
  file: PathBuf,
  before: Permissions,
}

impl Drop for Held {
  fn drop(&mut self) {
    mark(&self.file, 0);
    let _ = fs::set_permissions(&self.file, self.before.clone());
  }
}

/// Others can read it, but nobody can write, replace or remove it before this is dropped.
pub fn nobody_changes(file: &Path) -> Held {
  let held = held(file);
  assert!(mark(file, libc::UF_IMMUTABLE));
  held
}

pub fn nobody_opens(file: &Path) -> Held {
  let held = held(file);
  fs::set_permissions(file, Permissions::from_mode(0o0)).unwrap();
  assert!(mark(file, libc::UF_IMMUTABLE));
  held
}

pub fn nobody_lists(folder: &Path) -> Held {
  nobody_opens(folder)
}

/// By its name alone, without the shell in front of it.
pub fn to_be_run(file: &Path) {
  fs::set_permissions(file, Permissions::from_mode(0o755)).unwrap();
}

fn held(file: &Path) -> Held {
  Held {
    file: file.into(),
    before: fs::metadata(file).unwrap().permissions(),
  }
}

fn mark(file: &Path, flags: u32) -> bool {
  let file = CString::new(file.as_os_str().as_bytes()).unwrap();
  // SAFETY: the path ends with a zero and outlives the call.
  unsafe { libc::chflags(file.as_ptr(), flags) == 0 }
}

pub fn log_in_use(file: &Path) -> File {
  let mut open = OpenOptions::new();
  let file = open.write(true).create(true).truncate(false).open(file).unwrap();
  file.try_lock().unwrap();
  file
}

pub fn made_and_written(file: &Path) -> (SystemTime, SystemTime) {
  let found = fs::metadata(file).unwrap();
  (found.created().unwrap(), found.modified().unwrap())
}

pub fn junction(link: &Path, target: &Path) {
  symlink(target, link).unwrap();
}

/// To a folder.
pub fn remove_link(link: &Path) {
  fs::remove_file(link).unwrap();
}

pub fn link_to_file(link: &Path, target: &Path) -> io::Result<()> {
  symlink(target, link)
}

pub fn link_to_folder(link: &Path, target: &Path) -> io::Result<()> {
  symlink(target, link)
}

pub fn quiet(command: &mut Command) -> &mut Command {
  command
}
