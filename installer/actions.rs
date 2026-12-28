//! `build.py` compiles this with `rustc` alone: a crate of the workspace would have every checkout build its dependencies anew.

use std::ffi::{OsString, c_void};
use std::fs::OpenOptions;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::ptr::null_mut;
use std::thread::sleep;
use std::time::Duration;

type Session = u32;
type Key = *mut c_void;

const ERROR_SUCCESS: u32 = 0;
const ERROR_MORE_DATA: u32 = 234;
const ERROR_INSTALL_FAILURE: u32 = 1603;
const ERROR_SHARING_VIOLATION: i32 = 32;
const ERROR_LOCK_VIOLATION: i32 = 33;
const MSIRUNMODE_REBOOTATEND: i32 = 6;
const MSIRUNMODE_REBOOTNOW: i32 = 7;
const KEY_ALL_ACCESS: u32 = 0xF003F;

#[link(name = "msi", kind = "raw-dylib")]
unsafe extern "system" {
  fn MsiGetPropertyW(session: Session, name: *const u16, value: *mut u16, units: *mut u32) -> u32;
  fn MsiSetPropertyW(session: Session, name: *const u16, value: *const u16) -> u32;
  fn MsiGetMode(session: Session, mode: i32) -> i32;
}

#[link(name = "advapi32", kind = "raw-dylib")]
unsafe extern "system" {
  fn RegOpenCurrentUser(access: u32, key: *mut Key) -> u32;
  fn RegDeleteTreeW(key: Key, below: *const u16) -> u32;
  fn RegCloseKey(key: Key) -> u32;
}

/// Windows Installer itself takes `GRÖSSE` for `Größe`, which are two folders.
#[unsafe(no_mangle)]
pub extern "system" fn FindOtherFolder(session: Session) -> u32 {
  let (Some(folder), Some(previous)) = (property(session, "INSTALLFOLDER"), property(session, "PREVIOUSFOLDER")) else {
    return ERROR_INSTALL_FAILURE;
  };
  let is_same = match (Path::new(&folder).canonicalize(), Path::new(&previous).canonicalize()) {
    (Ok(folder), Ok(previous)) => folder == previous,
    _ => folder.to_string_lossy().to_lowercase() == previous.to_string_lossy().to_lowercase(),
  };
  set(session, "OtherFolder", if is_same { "" } else { "1" })
}

#[unsafe(no_mangle)]
pub extern "system" fn FindInUse(session: Session) -> u32 {
  let (Some(folder), Some(files)) = (property(session, "INSTALLFOLDER"), property(session, "OurFiles")) else {
    return ERROR_INSTALL_FAILURE;
  };
  let files = files.to_string_lossy();
  let used: Vec<&str> = files
    .split(';')
    .filter(|file| is_in_use(&Path::new(&folder).join(file)))
    .collect();
  set(session, "InUse", &used.join(", "))
}

#[unsafe(no_mangle)]
pub extern "system" fn FindRestart(session: Session) -> u32 {
  // SAFETY: it takes two numbers, and Windows Installer has given us the first.
  let wanted = [MSIRUNMODE_REBOOTATEND, MSIRUNMODE_REBOOTNOW]
    .iter()
    .any(|mode| unsafe { MsiGetMode(session, *mode) } != 0);
  set(session, "WantsRestart", if wanted { "1" } else { "" })
}

/// Runs when an install is taken back: Windows Installer then leaves what it wrote under the installed apps of the person.
#[unsafe(no_mangle)]
pub extern "system" fn ForgetProduct(session: Session) -> u32 {
  let code = property(session, "CustomActionData").unwrap_or_default();
  let code = code.to_string_lossy();
  // Without a name the whole list would go.
  if code.len() != 38 || !code.starts_with('{') || !code.ends_with('}') {
    return ERROR_SUCCESS;
  }
  let app = wide(&format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{code}"));
  let mut person: Key = null_mut();
  // SAFETY: Windows writes the key into `person`, which is used only if that went well and closed once. The text ends with a zero.
  unsafe {
    if RegOpenCurrentUser(KEY_ALL_ACCESS, &mut person) == ERROR_SUCCESS {
      RegDeleteTreeW(person, app.as_ptr());
      RegCloseKey(person);
    }
  }
  ERROR_SUCCESS
}

/// Windows lets nobody write into a program that runs, whoever has started it.
fn is_in_use(file: &Path) -> bool {
  // A virus scanner has a file open for a moment.
  for _ in 0..10 {
    let opened = OpenOptions::new().read(true).write(true).share_mode(0).open(file);
    let code = opened.err().and_then(|error| error.raw_os_error());
    if !matches!(code, Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)) {
      return false;
    }
    sleep(Duration::from_millis(200));
  }
  true
}

fn property(session: Session, name: &str) -> Option<OsString> {
  let name = wide(name);
  let mut units = 0;
  let mut nothing = 0_u16;
  // SAFETY: the name ends with a zero, and with no room given Windows only says how much it needs.
  let asked = unsafe { MsiGetPropertyW(session, name.as_ptr(), &mut nothing, &mut units) };
  if asked != ERROR_MORE_DATA {
    return None;
  }
  units += 1;
  let mut value = vec![0_u16; units as usize];
  // SAFETY: as above, and the value has room for this many units.
  let read = unsafe { MsiGetPropertyW(session, name.as_ptr(), value.as_mut_ptr(), &mut units) };
  (read == ERROR_SUCCESS).then(|| OsString::from_wide(&value[..units as usize]))
}

fn set(session: Session, name: &str, value: &str) -> u32 {
  let (name, value) = (wide(name), wide(value));
  // SAFETY: both texts end with a zero, and Windows only reads them.
  match unsafe { MsiSetPropertyW(session, name.as_ptr(), value.as_ptr()) } {
    ERROR_SUCCESS => ERROR_SUCCESS,
    _ => ERROR_INSTALL_FAILURE,
  }
}

fn wide(text: &str) -> Vec<u16> {
  std::ffi::OsStr::new(text).encode_wide().chain([0]).collect()
}
