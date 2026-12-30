use std::fs;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Component, Path, Prefix};
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Authorization::{
  ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::Storage::FileSystem::{
  CreateDirectoryW, GetDriveTypeW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};

use crate::local::person::{check, me};

const REMOTE: u32 = 4;

/// Outside of the person's own folders everybody on the computer could read what is in a new one, and sign-ins are. One that is
/// there keeps its rights.
pub fn make_private(folder: &Path) -> io::Result<()> {
  if folder.is_dir() {
    return Ok(());
  }
  if let Some(around) = folder.parent() {
    fs::create_dir_all(around)?;
  }
  let me = me()?;
  // The person, Windows and its administrators, for all that is in it, and nothing inherited.
  let rights = format!("D:P(A;OICI;FA;;;{me})(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)\0");
  let rights: Vec<u16> = rights.encode_utf16().collect();
  let folder = wide(&std::path::absolute(folder)?);
  let mut descriptor = null_mut();
  // SAFETY: the texts end with a zero. The descriptor is ours to free, after the last use of what points to it.
  unsafe {
    check(ConvertStringSecurityDescriptorToSecurityDescriptorW(
      rights.as_ptr(),
      SDDL_REVISION_1,
      &mut descriptor,
      null_mut(),
    ))?;
    let attributes = SECURITY_ATTRIBUTES {
      nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
      lpSecurityDescriptor: descriptor,
      bInheritHandle: 0,
    };
    let made = check(CreateDirectoryW(folder.as_ptr(), &attributes));
    LocalFree(descriptor);
    made
  }
}

pub fn replace(new: &Path, old: &Path) -> io::Result<()> {
  let (new, old) = (wide(new), wide(old));
  // SAFETY: both texts end with a zero.
  unsafe {
    check(MoveFileExW(
      new.as_ptr(),
      old.as_ptr(),
      MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
    ))
  }
}

pub fn is_on_the_network(folder: &Path) -> bool {
  let Some(Component::Prefix(prefix)) = folder.components().next() else {
    return false;
  };
  let letter = match prefix.kind() {
    Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => letter,
    Prefix::UNC(..) | Prefix::VerbatimUNC(..) => return true,
    _ => return false,
  };
  let drive = wide(Path::new(&format!("{}:\\", char::from(letter))));
  // SAFETY: the text ends with a zero.
  unsafe { GetDriveTypeW(drive.as_ptr()) == REMOTE }
}

fn wide(path: &Path) -> Vec<u16> {
  path.as_os_str().encode_wide().chain([0]).collect()
}
