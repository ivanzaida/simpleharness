#[path = "windows/browsers.rs"]
mod browsers;

use std::env;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{FileTypeExt, OpenOptionsExt, symlink_dir, symlink_file};
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::ptr::null_mut;
use std::sync::Arc;

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Storage::FileSystem::{
  FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDiskFreeSpaceExW,
  MOVEFILE_WRITE_THROUGH, MoveFileExW,
};
use windows_sys::core::BOOL;

pub use self::browsers::{browsers_in, ends_our_browser};
use super::Opens;
use crate::process::let_children_outlive_this_program;
use crate::tools::path::is_junction;
use crate::update::opens_window;

const WINDOW: &str = "simpleharness.exe";
const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
const MOUNT_POINT: u32 = 0xA000_0003;

#[link(name = "kernel32")]
unsafe extern "system" {
  fn DeviceIoControl(
    device: HANDLE,
    code: u32,
    given: *const u8,
    given_size: u32,
    gets: *mut u8,
    gets_size: u32,
    got: *mut u32,
    overlapped: *mut u8,
  ) -> BOOL;
}

pub fn opens_the_app() -> Option<Arc<Opens>> {
  let window = env::current_exe().ok()?.with_file_name(WINDOW);
  Some(Arc::new(move || {
    let_children_outlive_this_program()?;
    opens_window(&window)
  }))
}

pub fn free(folder: &Path) -> io::Result<u64> {
  let folder: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
  let mut free = 0;
  // SAFETY: the text ends with a zero, and Windows writes one number.
  let done = unsafe { GetDiskFreeSpaceExW(folder.as_ptr(), &mut free, null_mut(), null_mut()) };
  match done {
    0 => Err(io::Error::last_os_error()),
    _ => Ok(free),
  }
}

/// Unlike `fs::rename` it takes the place of nothing.
pub fn puts(from: &Path, to: &Path) -> io::Result<()> {
  let long = |path: &Path| -> Vec<u16> {
    let path = format!(r"\\?\{}", super::shown(path).replace('/', r"\"));
    path.encode_utf16().chain([0]).collect()
  };
  // SAFETY: both texts end with a zero.
  match unsafe { MoveFileExW(long(from).as_ptr(), long(to).as_ptr(), MOVEFILE_WRITE_THROUGH) } {
    0 => Err(io::Error::last_os_error()),
    _ => Ok(()),
  }
}

pub fn only_ours(options: &mut OpenOptions) -> &mut OpenOptions {
  options.share_mode(0)
}

pub fn stays_there(options: &mut OpenOptions) -> &mut OpenOptions {
  options.share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
}

pub fn links(like: &Path, target: &Path, link: &Path) -> io::Result<()> {
  if is_junction(like) {
    return junction(target, link);
  }
  match fs::symlink_metadata(like)?.file_type().is_symlink_dir() {
    true => symlink_dir(target, link),
    false => symlink_file(target, link),
  }
}

/// Unlike the other kind of link anybody may make one, but the standard library cannot.
fn junction(target: &Path, link: &Path) -> io::Result<()> {
  let shown: Vec<u16> = super::shown(target).replace('/', r"\").encode_utf16().collect();
  let mut real: Vec<u16> = r"\??\".encode_utf16().collect();
  real.extend(&shown);
  let (shown_size, real_size) = (shown.len() * 2, real.len() * 2);
  let too_long = |_| io::Error::from(io::ErrorKind::InvalidFilename);
  let mut data = Vec::new();
  let after_the_head = u16::try_from(8 + real_size + 2 + shown_size + 2).map_err(too_long)?;
  data.extend(MOUNT_POINT.to_le_bytes());
  // Where each name begins behind this head and how long it is. A zero stands behind each.
  for field in [
    after_the_head,
    0,
    0,
    real_size as u16,
    real_size as u16 + 2,
    shown_size as u16,
  ] {
    data.extend(field.to_le_bytes());
  }
  for unit in real.iter().chain(&[0]).chain(&shown).chain(&[0]) {
    data.extend(unit.to_le_bytes());
  }
  fs::create_dir(link)?;
  let folder = File::options()
    .write(true)
    .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
    .open(link)?;
  let mut got = 0;
  // SAFETY: the folder is open, and Windows reads no more than the length of `data`.
  let done = unsafe {
    DeviceIoControl(
      folder.as_raw_handle(),
      FSCTL_SET_REPARSE_POINT,
      data.as_ptr(),
      data.len() as u32,
      null_mut(),
      0,
      &mut got,
      null_mut(),
    )
  };
  if done == 0 {
    let error = io::Error::last_os_error();
    drop(folder);
    let _ = fs::remove_dir(link);
    return Err(error);
  }
  Ok(())
}

pub fn removes_link(link: &Path, found: &Metadata) -> io::Result<()> {
  match found.file_type().is_symlink_file() {
    true => fs::remove_file(link),
    false => fs::remove_dir(link),
  }
}

#[expect(clippy::permissions_set_readonly_false, reason = "on Windows it lets nobody else in")]
pub fn may_be_removed(file: &Path, found: &Metadata) -> io::Result<()> {
  let mut rights = found.permissions();
  if !rights.readonly() {
    return Ok(());
  }
  rights.set_readonly(false);
  fs::set_permissions(file, rights)
}
