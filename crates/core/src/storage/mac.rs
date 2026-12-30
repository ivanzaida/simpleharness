use std::ffi::CString;
use std::fs::{self, Metadata, OpenOptions};
use std::io;
use std::mem::zeroed;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::sync::Arc;

use super::Opens;
use super::browsers::Browsers;

/// There they stay in Application Support.
pub fn opens_the_app() -> Option<Arc<Opens>> {
  None
}

pub fn browsers_in(_: &Path) -> io::Result<Browsers> {
  Ok(Browsers::default())
}

pub fn ends_our_browser(_: &Path) -> io::Result<()> {
  Ok(())
}

pub fn free(folder: &Path) -> io::Result<u64> {
  let folder = CString::new(folder.as_os_str().as_bytes())?;
  // SAFETY: the text ends with a zero, and the structure is one of numbers only.
  let (done, found) = unsafe {
    let mut found: libc::statvfs = zeroed();
    (libc::statvfs(folder.as_ptr(), &mut found), found)
  };
  match done {
    0 => Ok(u64::from(found.f_bavail) * found.f_frsize),
    _ => Err(io::Error::last_os_error()),
  }
}

pub fn puts(from: &Path, to: &Path) -> io::Result<()> {
  if fs::symlink_metadata(to).is_ok() {
    return Err(io::ErrorKind::AlreadyExists.into());
  }
  fs::rename(from, to)
}

pub fn only_ours(options: &mut OpenOptions) -> &mut OpenOptions {
  options
}

pub fn stays_there(options: &mut OpenOptions) -> &mut OpenOptions {
  options
}

pub fn links(_: &Path, target: &Path, link: &Path) -> io::Result<()> {
  symlink(target, link)
}

pub fn removes_link(link: &Path, _: &Metadata) -> io::Result<()> {
  fs::remove_file(link)
}

pub fn may_be_removed(_: &Path, _: &Metadata) -> io::Result<()> {
  Ok(())
}
