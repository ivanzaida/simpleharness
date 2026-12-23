//! `ReplaceFileW` would keep rights, attributes and streams by itself, but it moves twice: after its errors 1176 and
//! 1177, or a crash between the moves, no file is left under the name. So a plain rename puts the new file in place.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::{iter, ptr};

use tempfile::{NamedTempFile, TempPath};
use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
use windows_sys::Win32::Security::{
  DACL_SECURITY_INFORMATION, GetKernelObjectSecurity, SE_DACL_AUTO_INHERIT_REQ, SE_DACL_AUTO_INHERITED,
  SetKernelObjectSecurity,
};
use windows_sys::Win32::Storage::FileSystem::{
  DELETE, FILE_FLAG_BACKUP_SEMANTICS, FILE_LIST_DIRECTORY, FILE_NAME_NORMALIZED, FILE_SHARE_DELETE, FILE_SHARE_READ,
  FILE_SHARE_WRITE, GetFinalPathNameByHandleW, MoveFileExW, WRITE_DAC,
};

/// The control word is the upper half of a security descriptor's first four bytes.
const AUTO_INHERITED: u32 = (SE_DACL_AUTO_INHERITED as u32) << 16;
const AUTO_INHERIT_REQ: u32 = (SE_DACL_AUTO_INHERIT_REQ as u32) << 16;

pub fn changed(shown: &str) -> String {
  format!("`{shown}` has changed since you read it. Read it again, then edit it.")
}

/// A rename asks only for the right to remove a file, and would replace one that nobody may write to.
/// Until it is closed nobody else can write into it.
pub fn open_to_replace(file: &Path) -> io::Result<File> {
  let mut options = OpenOptions::new();
  options
    .access_mode(GENERIC_READ | GENERIC_WRITE | DELETE)
    .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE);
  open_there(file, &options)
}

/// Until it is closed, no link can take its place or that of a folder above: Windows renames and removes neither.
pub fn open_folder(folder: &Path) -> io::Result<File> {
  let mut options = OpenOptions::new();
  options
    .access_mode(FILE_LIST_DIRECTORY)
    .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
    .custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
  let opened = open_there(folder, &options)?;
  match opened.metadata()?.is_dir() {
    true => Ok(opened),
    false => Err(io::ErrorKind::NotADirectory.into()),
  }
}

fn open_there(path: &Path, options: &OpenOptions) -> io::Result<File> {
  let opened = options.open(path)?;
  match is_at(&opened, path) {
    true => Ok(opened),
    false => Err(io::Error::new(
      io::ErrorKind::NotFound,
      "a folder on the way has become a link",
    )),
  }
}

/// `false` also if a link leads there.
pub fn is_at(opened: &File, path: &Path) -> bool {
  let mut real = vec![0_u16; 512];
  loop {
    let room = real.len() as u32;
    // SAFETY: the handle is open, and `real` has room for `room` characters.
    let length =
      unsafe { GetFinalPathNameByHandleW(opened.as_raw_handle(), real.as_mut_ptr(), room, FILE_NAME_NORMALIZED) };
    if length <= room {
      real.truncate(length as usize);
      return length > 0 && path.as_os_str() == OsString::from_wide(&real);
    }
    real.resize(length as usize, 0);
  }
}

pub fn move_to_free(from: &Path, to: &Path) -> io::Result<()> {
  let wide = |path: &Path| -> Vec<u16> { path.as_os_str().encode_wide().chain(iter::once(0)).collect() };
  let (from, to) = (wide(from), wide(to));
  // SAFETY: both end with a zero and outlive the call.
  match unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } {
    0 => Err(io::Error::last_os_error()),
    _ => Ok(()),
  }
}

pub fn keep_beside(name: &Path, file: &Path, contents: &[u8]) -> io::Result<TempPath> {
  let linked = make_as(name, |name| fs::hard_link(file, name));
  linked.map(NamedTempFile::into_temp_path).or_else(|error| {
    tracing::debug!(%error, "no second name for a file, so it is copied");
    write_beside(name, Some(file), contents)
  })
}

/// `name` has to be beside the place it is for: only on the same disk can one move put it there.
pub fn write_beside(name: &Path, like: Option<&Path>, contents: &[u8]) -> io::Result<TempPath> {
  let new = create(name)?;
  let Some(like) = like else {
    new.as_file().write_all(contents)?;
    new.as_file().sync_all()?;
    return Ok(new.into_temp_path());
  };
  let rights = rights(&File::open(like)?)?;
  // Before anything is in it, so that nobody can read what the old file kept from them.
  give_rights(new.as_file(), &rights)?;
  let new = new.into_temp_path();
  // This brings the attributes and the streams along. The contents go again.
  fs::copy(like, &new)?;
  let mut writing = OpenOptions::new().read(true).write(true).open(&new)?;
  writing.set_len(0)?;
  writing.write_all(contents)?;
  // Otherwise a power cut after the move could leave a file without its contents.
  writing.sync_all()?;
  has_rights(&writing, &rights)?;
  Ok(new)
}

/// Until it is closed nobody else can open it, and so nobody keeps a handle from the time before it got its own rights.
fn create(name: &Path) -> io::Result<NamedTempFile> {
  // Opened by ourselves, because tempfile marks its own files as temporary, and the mark would stay.
  make_as(name, |path| {
    OpenOptions::new()
      .write(true)
      .access_mode(GENERIC_READ | GENERIC_WRITE | WRITE_DAC)
      // tempfile removes it while it is still open.
      .share_mode(FILE_SHARE_DELETE)
      .create_new(true)
      .open(path)
  })
}

/// Under exactly this name, for the chat knows it already.
fn make_as<T>(name: &Path, make: impl FnMut(&Path) -> io::Result<T>) -> io::Result<NamedTempFile<T>> {
  let mut named = tempfile::Builder::new();
  named
    .prefix(name.file_name().unwrap_or_default())
    .rand_bytes(0)
    .make_in(name.parent().unwrap_or(name), make)
}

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

fn give_rights(file: &File, wanted: &[u32]) -> io::Result<()> {
  // Mostly both have what the folder gives, and a disk without rights could not set any.
  if rights(file)? == wanted {
    return Ok(());
  }
  let mut given = wanted.to_vec();
  // Windows keeps the mark "inherited from the folder" only if it is asked to.
  if let Some(first) = given.first_mut()
    && *first & AUTO_INHERITED != 0
  {
    *first |= AUTO_INHERIT_REQ;
  }
  // SAFETY: the handle is open, and `given` is a whole descriptor that Windows gave us.
  let done = unsafe {
    SetKernelObjectSecurity(
      file.as_raw_handle(),
      DACL_SECURITY_INFORMATION,
      given.as_mut_ptr().cast(),
    )
  };
  if done == 0 {
    return Err(io::Error::last_os_error());
  }
  has_rights(file, wanted)
}

fn has_rights(file: &File, wanted: &[u32]) -> io::Result<()> {
  if rights(file)? == wanted {
    Ok(())
  } else {
    Err(io::Error::other("it has access rights that a new file cannot be given"))
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn edit_lets_nobody_open_the_new_file_before_it_has_its_rights() {
    let folder = tempfile::tempdir().unwrap();
    let new = create(&folder.path().join("a.txt")).unwrap();
    assert!(File::open(new.path()).is_err());
    drop(new);
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
  }
}
