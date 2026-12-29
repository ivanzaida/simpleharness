//! `build.py` compiles this with `rustc` alone: a crate of the workspace would have every checkout build its dependencies anew.

use std::ffi::OsString;
use std::fs::OpenOptions;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::thread::sleep;
use std::time::Duration;

type Session = u32;
type Record = u32;

const ERROR_SUCCESS: u32 = 0;
const ERROR_MORE_DATA: u32 = 234;
const ERROR_INSTALL_FAILURE: u32 = 1603;
const ERROR_SHARING_VIOLATION: i32 = 32;
const ERROR_LOCK_VIOLATION: i32 = 33;
const ERROR_INSTALL_USEREXIT: u32 = 1602;
const INSTALLMESSAGE_COMMONDATA: u32 = 0x0B00_0000;
const CANCEL_BUTTON: i32 = 2;
const HIDDEN: i32 = 0;
const IDCANCEL: i32 = 2;
const MSIRUNMODE_REBOOTATEND: i32 = 6;
const MSIRUNMODE_REBOOTNOW: i32 = 7;

#[link(name = "msi", kind = "raw-dylib")]
unsafe extern "system" {
  fn MsiGetPropertyW(session: Session, name: *const u16, value: *mut u16, units: *mut u32) -> u32;
  fn MsiSetPropertyW(session: Session, name: *const u16, value: *const u16) -> u32;
  fn MsiGetMode(session: Session, mode: i32) -> i32;
  fn MsiCreateRecord(fields: u32) -> Record;
  fn MsiRecordSetInteger(record: Record, field: u32, value: i32) -> u32;
  fn MsiProcessMessage(session: Session, kind: u32, record: Record) -> i32;
  fn MsiCloseHandle(record: Record) -> u32;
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

#[unsafe(no_mangle)]
pub extern "system" fn HideCancel(session: Session) -> u32 {
  // SAFETY: all of them take numbers, and the record is closed once.
  let answer = unsafe {
    let record = MsiCreateRecord(2);
    MsiRecordSetInteger(record, 1, CANCEL_BUTTON);
    MsiRecordSetInteger(record, 2, HIDDEN);
    let answer = MsiProcessMessage(session, INSTALLMESSAGE_COMMONDATA, record);
    MsiCloseHandle(record);
    answer
  };
  // It was pressed before, and until now all can be taken back.
  if answer == IDCANCEL {
    ERROR_INSTALL_USEREXIT
  } else {
    ERROR_SUCCESS
  }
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
