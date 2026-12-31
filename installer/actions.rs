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
/// It has no window that could be closed, and no agent works in it. The next window starts it again.
const REMOTE: &str = "simpleharness-remote.exe";
const HKEY_CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;
const TH32CS_SNAPPROCESS: u32 = 2;
const PROCESS_TERMINATE: u32 = 1;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const LONGEST: usize = 32_768;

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

#[link(name = "advapi32", kind = "raw-dylib")]
unsafe extern "system" {
  fn RegDeleteKeyValueW(key: isize, name: *const u16, value: *const u16) -> u32;
}

#[repr(C)]
struct Process {
  size: u32,
  usage: u32,
  number: u32,
  heap: usize,
  module: u32,
  threads: u32,
  parent: u32,
  priority: i32,
  flags: u32,
  name: [u16; 260],
}

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
  fn CreateToolhelp32Snapshot(flags: u32, process: u32) -> isize;
  fn Process32FirstW(list: isize, process: *mut Process) -> i32;
  fn Process32NextW(list: isize, process: *mut Process) -> i32;
  fn OpenProcess(rights: u32, inherits: i32, process: u32) -> isize;
  fn QueryFullProcessImageNameW(process: isize, flags: u32, name: *mut u16, units: *mut u32) -> i32;
  fn TerminateProcess(process: isize, code: u32) -> i32;
  fn CloseHandle(handle: isize) -> i32;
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
  let folder = Path::new(&folder);
  let mut used: Vec<&str> = files.split(';').filter(|file| is_in_use(&folder.join(file))).collect();
  if used == [REMOTE] {
    ends(&folder.join(REMOTE));
    used.retain(|file| is_in_use(&folder.join(file)));
  }
  set(session, "InUse", &used.join(", "))
}

#[unsafe(no_mangle)]
pub extern "system" fn ForgetSignIn(_: Session) -> u32 {
  let run = wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
  let name = wide("simpleharness-remote");
  // SAFETY: both texts end with a zero, and Windows only reads them.
  unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, run.as_ptr(), name.as_ptr()) };
  ERROR_SUCCESS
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

/// Another copy of the app can lie in another folder, and its programs go on.
fn ends(program: &Path) {
  let Ok(program) = program.canonicalize() else { return };
  // SAFETY: a process of zeros is a valid one, and says below how large it is.
  let mut process: Process = unsafe { std::mem::zeroed() };
  process.size = size_of::<Process>() as u32;
  // SAFETY: the list is open until it is closed below, and Windows writes no more than `size` says.
  unsafe {
    let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    let mut is_there = Process32FirstW(list, &mut process) != 0;
    while is_there {
      let end = process.name.iter().position(|unit| *unit == 0).unwrap_or(process.name.len());
      if String::from_utf16_lossy(&process.name[..end]).eq_ignore_ascii_case(REMOTE) {
        ends_if_it_is(process.number, &program);
      }
      is_there = Process32NextW(list, &mut process) != 0;
    }
    CloseHandle(list);
  }
}

fn ends_if_it_is(number: u32, program: &Path) {
  // SAFETY: the handle is closed once, and the name has room for as many units as are told.
  unsafe {
    let process = OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, 0, number);
    if process == 0 {
      return;
    }
    let (mut name, mut units) = (vec![0_u16; LONGEST], LONGEST as u32);
    if QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &mut units) != 0 {
      let file = OsString::from_wide(&name[..units as usize]);
      if Path::new(&file).canonicalize().is_ok_and(|file| file == program) {
        TerminateProcess(process, 0);
      }
    }
    CloseHandle(process);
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
