use std::fs::{self, File};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, Prefix};
use std::ptr::null_mut;
use std::slice;

use windows_sys::Win32::Foundation::{ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION, ERROR_SUCCESS, LocalFree};
use windows_sys::Win32::Security::Authorization::{
  ConvertSecurityDescriptorToStringSecurityDescriptorW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
  GetNamedSecurityInfoW, SDDL_REVISION_1, SE_FILE_OBJECT, SetNamedSecurityInfoW,
};
use windows_sys::Win32::Security::{
  DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
  SECURITY_ATTRIBUTES, UNPROTECTED_DACL_SECURITY_INFORMATION,
};
use windows_sys::Win32::Storage::FileSystem::{
  BY_HANDLE_FILE_INFORMATION, CreateDirectoryW, FILE_FLAG_BACKUP_SEMANTICS, GetDriveTypeW, GetFileInformationByHandle,
  GetVolumeInformationByHandleW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};

use crate::local::person::{check, me};

const REMOTE: u32 = 4;
const FILE_PERSISTENT_ACLS: u32 = 8;

struct Descriptor(PSECURITY_DESCRIPTOR);

impl Descriptor {
  fn of(rights: &str) -> io::Result<Self> {
    let rights = wide(Path::new(rights));
    let mut descriptor = null_mut();
    // SAFETY: the text ends with a zero. What comes back is freed when this is dropped.
    unsafe {
      check(ConvertStringSecurityDescriptorToSecurityDescriptorW(
        rights.as_ptr(),
        SDDL_REVISION_1,
        &mut descriptor,
        null_mut(),
      ))?;
    }
    Ok(Self(descriptor))
  }
}

impl Drop for Descriptor {
  fn drop(&mut self) {
    // SAFETY: Windows has made it for us with `LocalAlloc`, and nothing points into it any more.
    unsafe { LocalFree(self.0) };
  }
}

/// The person, Windows and its administrators, for all that is in it, and nothing inherited.
fn private() -> io::Result<String> {
  let me = me()?;
  Ok(format!("D:P(A;OICI;FA;;;{me})(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)"))
}

/// Outside of the person's own folders everybody on the computer could read what is in a new one, and sign-ins are.
pub fn make_private(folder: &Path) -> io::Result<()> {
  let there = folder.ancestors().find(|around| around.is_dir());
  if !keeps_rights(there.unwrap_or(folder))? {
    return Err(io::ErrorKind::Unsupported.into());
  }
  if folder.is_dir() {
    return set_rights(folder, &private()?);
  }
  if let Some(around) = folder.parent() {
    fs::create_dir_all(around)?;
  }
  let descriptor = Descriptor::of(&private()?)?;
  let folder = wide(&std::path::absolute(folder)?);
  let attributes = SECURITY_ATTRIBUTES {
    nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
    lpSecurityDescriptor: descriptor.0,
    bInheritHandle: 0,
  };
  // SAFETY: the text ends with a zero, and the descriptor lives until the end.
  unsafe { check(CreateDirectoryW(folder.as_ptr(), &attributes)) }
}

pub fn rights(folder: &Path) -> io::Result<String> {
  let folder = wide(folder);
  let (mut descriptor, mut text, mut length) = (null_mut(), null_mut(), 0);
  // SAFETY: the path ends with a zero. The descriptor and the text are ours to free, the text after it is copied.
  unsafe {
    done(GetNamedSecurityInfoW(
      folder.as_ptr(),
      SE_FILE_OBJECT,
      DACL_SECURITY_INFORMATION,
      null_mut(),
      null_mut(),
      null_mut(),
      null_mut(),
      &mut descriptor,
    ))?;
    let descriptor = Descriptor(descriptor);
    check(ConvertSecurityDescriptorToStringSecurityDescriptorW(
      descriptor.0,
      SDDL_REVISION_1,
      DACL_SECURITY_INFORMATION,
      &mut text,
      &mut length,
    ))?;
    let rights = String::from_utf16_lossy(slice::from_raw_parts(text, length as usize));
    LocalFree(text.cast());
    Ok(rights.trim_end_matches('\0').to_owned())
  }
}

pub fn set_rights(folder: &Path, rights: &str) -> io::Result<()> {
  let descriptor = Descriptor::of(rights)?;
  let flags = rights.strip_prefix("D:").and_then(|rights| rights.split('(').next());
  let inherits = match flags.is_some_and(|flags| flags.contains('P')) {
    true => PROTECTED_DACL_SECURITY_INFORMATION,
    false => UNPROTECTED_DACL_SECURITY_INFORMATION,
  };
  let folder = wide(folder);
  let (mut is_there, mut is_by_default, mut list) = (0, 0, null_mut());
  // SAFETY: the path ends with a zero, and the list points into the descriptor, which lives until the end.
  unsafe {
    check(GetSecurityDescriptorDacl(
      descriptor.0,
      &mut is_there,
      &mut list,
      &mut is_by_default,
    ))?;
    done(SetNamedSecurityInfoW(
      folder.as_ptr(),
      SE_FILE_OBJECT,
      DACL_SECURITY_INFORMATION | inherits,
      null_mut(),
      null_mut(),
      list,
      null_mut(),
    ))
  }
}

fn done(code: u32) -> io::Result<()> {
  match code {
    ERROR_SUCCESS => Ok(()),
    code => Err(io::Error::from_raw_os_error(code as i32)),
  }
}

/// Without a right to read anything in it.
fn opened(folder: &Path) -> io::Result<File> {
  let mut open = File::options();
  open
    .access_mode(0)
    .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
    .open(folder)
}

/// A disk for cameras and the like has no rights: whoever gets at it reads all of it.
pub fn keeps_rights(folder: &Path) -> io::Result<bool> {
  let folder = opened(folder)?;
  let mut flags = 0;
  // SAFETY: the handle is open, and Windows writes one number.
  unsafe {
    check(GetVolumeInformationByHandleW(
      folder.as_raw_handle(),
      null_mut(),
      0,
      null_mut(),
      null_mut(),
      &mut flags,
      null_mut(),
      0,
    ))?;
  }
  Ok(flags & FILE_PERSISTENT_ACLS != 0)
}

pub fn numbers(folder: &Path) -> io::Result<(u32, u64)> {
  let folder = opened(folder)?;
  let mut found = BY_HANDLE_FILE_INFORMATION::default();
  // SAFETY: the handle is open, and `found` is what the call fills.
  unsafe { check(GetFileInformationByHandle(folder.as_raw_handle(), &mut found))? };
  let number = u64::from(found.nFileIndexHigh) << 32 | u64::from(found.nFileIndexLow);
  Ok((found.dwVolumeSerialNumber, number))
}

pub fn is_in_use(error: &io::Error) -> bool {
  let is = |code: u32| error.raw_os_error() == Some(code as i32);
  is(ERROR_SHARING_VIOLATION) || is(ERROR_LOCK_VIOLATION)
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
