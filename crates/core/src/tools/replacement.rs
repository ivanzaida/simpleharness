//! New contents for a file that is there: ready beside it first, then in its place with one move.
//!
//! `ReplaceFileW` would keep the rights, attributes and streams by itself, but it moves twice: its documentation has
//! two errors, 1176 and 1177, after which no file is left under the name, and a crash between the moves does the same.
//! So the new file gets them here, and a plain rename puts it in place.

use std::ffi::c_void;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, RawHandle};
use std::path::{Path, PathBuf};
use std::ptr;

use tempfile::TempPath;

use super::log::hash;
use super::path::Place;

const DELETE: u32 = 0x0001_0000;
const WRITE_DAC: u32 = 0x0004_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const GENERIC_READ: u32 = 0x8000_0000;
const FILE_SHARE_READ: u32 = 1;
const FILE_SHARE_DELETE: u32 = 4;
const DACL_SECURITY_INFORMATION: u32 = 4;
/// Two bits of a security descriptor's control word, which is the upper half of its first four bytes.
const SE_DACL_AUTO_INHERIT_REQ: u32 = 0x0100 << 16;
const SE_DACL_AUTO_INHERITED: u32 = 0x0400 << 16;

#[link(name = "advapi32")]
unsafe extern "system" {
  fn GetKernelObjectSecurity(object: RawHandle, which: u32, found: *mut c_void, length: u32, needed: *mut u32) -> i32;
  fn SetKernelObjectSecurity(object: RawHandle, which: u32, wanted: *const c_void) -> i32;
}

/// The new file. Dropping it removes it again.
pub struct Replacement {
  file: PathBuf,
  shown: String,
  /// The hash of the contents it is to replace.
  before: String,
  new: TempPath,
}

impl Replacement {
  /// Writes the contents into a new file beside the old one: only on the same disk can one move put it in place. The
  /// error is for the model.
  pub fn prepare(place: &Place, before: &str, contents: &[u8]) -> Result<Self, String> {
    let refused = |error: io::Error| cannot_write(&place.shown, &error);
    let new = write_beside(&place.full, contents).map_err(refused)?;
    Ok(Self {
      file: place.full.clone(),
      shown: place.shown.clone(),
      before: before.into(),
      new,
    })
  }

  /// Puts it in place of the old file, if that is still the one the agent has read. The error is for the model.
  pub fn put(self) -> Result<(), String> {
    // A folder on the way can have become a link since the path was resolved.
    if !self.file.canonicalize().is_ok_and(|real| real == self.file) {
      return Err(changed(&self.shown));
    }
    let refused = |error: io::Error| cannot_write(&self.shown, &error);
    // As long as this is open, no other program can write into the file.
    let mut old = open_to_replace(&self.file).map_err(refused)?;
    let mut contents = Vec::new();
    old.read_to_end(&mut contents).map_err(refused)?;
    if hash(&contents) != self.before {
      return Err(changed(&self.shown));
    }
    // `fs::rename` can replace a file that is open, but not on every disk: FAT and network shares want it closed.
    fs::rename(&self.new, &self.file)
      .or_else(|_| {
        drop(old);
        fs::rename(&self.new, &self.file)
      })
      .map_err(refused)
  }
}

pub fn changed(shown: &str) -> String {
  format!("`{shown}` has changed since you read it. Read it again, then edit it.")
}

fn cannot_write(shown: &str, error: &io::Error) -> String {
  format!(
    "`{shown}` cannot be written: {error}. Nothing was changed. It may be write-protected, or open in another program. \
     Try again, or tell the user."
  )
}

/// With the rights that it takes to write into the file and to remove it. A rename alone asks only for the second, and
/// would replace a file that nobody may write to.
fn open_to_replace(file: &Path) -> io::Result<File> {
  OpenOptions::new()
    .access_mode(GENERIC_READ | GENERIC_WRITE | DELETE)
    .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
    .open(file)
}

fn write_beside(file: &Path, contents: &[u8]) -> io::Result<TempPath> {
  let rights = rights(&open_to_replace(file)?)?;
  // Opened by ourselves, because tempfile marks its own files as temporary, and the mark would stay.
  let new = tempfile::Builder::new()
    .prefix(".simpleharness-")
    .make_in(file.parent().unwrap_or(file), |path| {
      OpenOptions::new()
        .write(true)
        .access_mode(GENERIC_READ | GENERIC_WRITE | WRITE_DAC)
        .create_new(true)
        .open(path)
    })?;
  // Before anything is in it, so that nobody can read what the old file kept from them.
  set_rights(new.as_file(), &rights)?;
  let new = new.into_temp_path();
  // This brings the attributes and the streams along. The contents go again.
  fs::copy(file, &new)?;
  let mut writing = OpenOptions::new().read(true).write(true).open(&new)?;
  writing.set_len(0)?;
  writing.write_all(contents)?;
  // Otherwise a power cut after the move could leave a file without its contents.
  writing.sync_all()?;
  if self::rights(&writing)? != rights {
    return Err(io::Error::other("it has access rights that a new file cannot be given"));
  }
  Ok(new)
}

/// Who may do what with the file: its security descriptor, with the DACL alone.
fn rights(file: &File) -> io::Result<Vec<u32>> {
  let mut length = 0;
  // SAFETY: the handle is open. With a length of 0 nothing is written but the length it takes.
  unsafe {
    GetKernelObjectSecurity(
      file.as_raw_handle(),
      DACL_SECURITY_INFORMATION,
      ptr::null_mut(),
      0,
      &mut length,
    );
  }
  // Windows wants it aligned to four bytes.
  let mut found = vec![0_u32; length.div_ceil(4) as usize];
  // SAFETY: the handle is open, and `found` has room for `length` bytes.
  let done = unsafe {
    GetKernelObjectSecurity(
      file.as_raw_handle(),
      DACL_SECURITY_INFORMATION,
      found.as_mut_ptr().cast(),
      length,
      &mut length,
    )
  };
  if done == 0 {
    return Err(io::Error::last_os_error());
  }
  Ok(found)
}

/// Whether they came out the same is for the caller to look at.
fn set_rights(file: &File, wanted: &[u32]) -> io::Result<()> {
  // Mostly both have what the folder gives, and a disk without rights could not set any.
  if rights(file)? == wanted {
    return Ok(());
  }
  let mut wanted = wanted.to_vec();
  // Windows keeps the mark "inherited from the folder" only if it is asked to.
  if let Some(first) = wanted.first_mut()
    && *first & SE_DACL_AUTO_INHERITED != 0
  {
    *first |= SE_DACL_AUTO_INHERIT_REQ;
  }
  // SAFETY: the handle is open, and `wanted` is a whole descriptor that Windows gave us.
  match unsafe { SetKernelObjectSecurity(file.as_raw_handle(), DACL_SECURITY_INFORMATION, wanted.as_ptr().cast()) } {
    0 => Err(io::Error::last_os_error()),
    _ => Ok(()),
  }
}
