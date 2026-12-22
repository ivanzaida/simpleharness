//! New contents for a file that is there: ready beside it first, then in its place with one move.
//!
//! `ReplaceFileW` would keep the rights, attributes and streams by itself, but it moves twice: its documentation has
//! two errors, 1176 and 1177, after which no file is left under the name, and a crash between the moves does the same.
//! So the new file gets them here, and a plain rename puts it in place.
//!
//! Its owner becomes the person's account. That matters only for a file that belonged to someone else.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::ptr;

use tempfile::{NamedTempFile, TempPath};
use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
use windows_sys::Win32::Security::{
  DACL_SECURITY_INFORMATION, GetKernelObjectSecurity, SE_DACL_AUTO_INHERIT_REQ, SE_DACL_AUTO_INHERITED,
  SetKernelObjectSecurity,
};
use windows_sys::Win32::Storage::FileSystem::{DELETE, FILE_SHARE_DELETE, FILE_SHARE_READ, WRITE_DAC};

use super::log::hash;
use super::path::Place;

/// Two bits of a security descriptor's control word, which is the upper half of its first four bytes.
const AUTO_INHERITED: u32 = (SE_DACL_AUTO_INHERITED as u32) << 16;
const AUTO_INHERIT_REQ: u32 = (SE_DACL_AUTO_INHERIT_REQ as u32) << 16;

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
    if !is_where_it_was(&place.full) {
      return Err(changed(&place.shown));
    }
    let refused = |error: io::Error| cannot_write(&place.shown, &error);
    let new = write_beside(&place.full, contents).map_err(refused)?;
    Ok(Self {
      file: place.full.clone(),
      shown: place.shown.clone(),
      before: before.into(),
      new,
    })
  }

  /// Looks whether the old file is still the one the agent has read. The error is for the model.
  pub fn check(self) -> Result<Checked, String> {
    if !is_where_it_was(&self.file) {
      return Err(changed(&self.shown));
    }
    let refused = |error: io::Error| cannot_write(&self.shown, &error);
    let mut old = open_to_replace(&self.file).map_err(refused)?;
    let mut contents = Vec::new();
    old.read_to_end(&mut contents).map_err(refused)?;
    if hash(&contents) != self.before {
      return Err(changed(&self.shown));
    }
    Ok(Checked { replacement: self, old })
  }
}

/// A [`Replacement`] for a file that no other program can write into any more, as long as this is held.
pub struct Checked {
  replacement: Replacement,
  old: File,
}

impl Checked {
  /// Puts the new file in place of the old one: the one step that changes something. The error is for the model.
  pub fn put(self) -> Result<(), String> {
    let Self { replacement, old } = self;
    let Replacement { file, shown, new, .. } = replacement;
    // `fs::rename` can replace a file that is open, but not on every disk: FAT and network shares want it closed.
    let moved = fs::rename(&new, &file).or_else(|_| {
      drop(old);
      fs::rename(&new, &file)
    });
    let Err(error) = moved else { return Ok(()) };
    let mut refusal = cannot_write(&shown, &error);
    // What keeps it from being moved, such as a virus scanner, can also keep it from being removed.
    let left = new.to_path_buf();
    if let Err(error) = new.close() {
      tracing::error!(%error, file = %left.display(), "the new file of an edit is left behind");
      let name = left.file_name().unwrap_or_default().to_string_lossy();
      refusal.push_str(&format!(
        " The new version is left beside it as `{name}`, because that file cannot be removed now. Tell the user."
      ));
    }
    Err(refusal)
  }
}

/// The file is gone if not, or a folder on the way has become a link since the path was resolved.
fn is_where_it_was(file: &Path) -> bool {
  file.canonicalize().is_ok_and(|real| real == file)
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
  let new = create_beside(file)?;
  // Before anything is in it, so that nobody can read what the old file kept from them.
  give_rights(new.as_file(), &rights)?;
  let new = new.into_temp_path();
  // This brings the attributes and the streams along. The contents go again.
  fs::copy(file, &new)?;
  let mut writing = OpenOptions::new().read(true).write(true).open(&new)?;
  writing.set_len(0)?;
  writing.write_all(contents)?;
  // Otherwise a power cut after the move could leave a file without its contents.
  writing.sync_all()?;
  has_rights(&writing, &rights)?;
  Ok(new)
}

/// An empty file, with the rights that the folder gives. Until it is closed nobody else can open it, and so nobody
/// keeps a handle from the time before it got its own rights.
fn create_beside(file: &Path) -> io::Result<NamedTempFile> {
  // Opened by ourselves, because tempfile marks its own files as temporary, and the mark would stay.
  tempfile::Builder::new()
    .prefix(".simpleharness-")
    .make_in(file.parent().unwrap_or(file), |path| {
      OpenOptions::new()
        .write(true)
        .access_mode(GENERIC_READ | GENERIC_WRITE | WRITE_DAC)
        // tempfile removes it while it is still open.
        .share_mode(FILE_SHARE_DELETE)
        .create_new(true)
        .open(path)
    })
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
    let new = create_beside(&folder.path().join("a.txt")).unwrap();
    assert!(File::open(new.path()).is_err());
    drop(new);
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
  }

  #[test]
  fn edit_names_the_new_file_if_it_cannot_be_removed() {
    let folder = tempfile::tempdir().unwrap();
    let place = Place {
      full: folder.path().canonicalize().unwrap().join("a.txt"),
      shown: "a.txt".into(),
      outside: false,
    };
    fs::write(&place.full, "old").unwrap();
    let ready = || {
      let new = Replacement::prepare(&place, &hash(b"old"), b"new").unwrap();
      new.check().unwrap()
    };

    let checked = ready();
    let name = checked
      .replacement
      .new
      .file_name()
      .unwrap()
      .to_string_lossy()
      .into_owned();
    // As a scanner might have it open: others may read, but not move or remove it.
    let mut scanner = OpenOptions::new();
    let scanner = scanner.read(true).share_mode(FILE_SHARE_READ);
    let held = scanner.open(&checked.replacement.new).unwrap();
    let refusal = checked.put().unwrap_err();
    assert!(refusal.contains(&name), "{refusal}");
    assert_eq!(fs::read_to_string(&place.full).unwrap(), "old");
    drop(held);
    fs::remove_file(folder.path().join(name)).unwrap();

    ready().put().unwrap();
    assert_eq!(fs::read_to_string(&place.full).unwrap(), "new");
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
  }
}
