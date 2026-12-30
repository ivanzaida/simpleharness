use std::ffi::c_void;
use std::fs;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::slice::from_raw_parts;

use windows_sys::Win32::Foundation::{HANDLE, LocalFree, UNICODE_STRING, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{
  OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess,
  WaitForSingleObject,
};
use windows_sys::Win32::UI::Shell::CommandLineToArgvW;

use crate::storage::below;
use crate::update::processes;

const BROWSERS: [&str; 3] = ["msedgewebview2.exe", "msedge.exe", "chrome.exe"];
const ITS_FOLDER: &str = "--user-data-dir=";
const COMMAND_LINE: i32 = 60;
/// The longest that Windows starts a program with, and what stands before it.
const ROOM: usize = 2 * 32_768 + size_of::<UNICODE_STRING>();

#[link(name = "ntdll")]
unsafe extern "system" {
  fn NtQueryInformationProcess(process: HANDLE, what: i32, into: *mut c_void, length: u32, written: *mut u32) -> i32;
}

pub fn has_browsers_in(folder: &Path) -> io::Result<bool> {
  let rights = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
  Ok(!browsers_in(folder, rights)?.is_empty())
}

pub fn ends_browsers_in(folder: &Path) -> io::Result<()> {
  let rights = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE;
  for browser in browsers_in(folder, rights)? {
    // SAFETY: the handle is open. It is the one whose folder was looked at, whoever has its number by now.
    unsafe { TerminateProcess(browser.as_raw_handle(), 1) };
  }
  Ok(())
}

/// Each says the folder it was started with, and so do the programs that it starts itself. One that cannot be asked belongs to
/// somebody else.
fn browsers_in(folder: &Path, rights: u32) -> io::Result<Vec<OwnedHandle>> {
  let is_a_browser = |name: &str| BROWSERS.iter().any(|browser| name.eq_ignore_ascii_case(browser));
  let all = processes()?.into_iter().filter(|process| is_a_browser(&process.name));
  let opened = all.filter_map(|process| {
    // SAFETY: a handle that is not null is ours to close.
    unsafe {
      let handle = OpenProcess(rights, 0, process.number);
      (!handle.is_null()).then(|| OwnedHandle::from_raw_handle(handle))
    }
  });
  let is_ours = |browser: &OwnedHandle| {
    // SAFETY: the handle is open.
    let has_ended = unsafe { WaitForSingleObject(browser.as_raw_handle(), 0) } == WAIT_OBJECT_0;
    !has_ended && folder_of(browser).is_some_and(|own| is_within(&own, folder))
  };
  Ok(opened.filter(is_ours).collect())
}

fn is_within(own: &Path, folder: &Path) -> bool {
  let real = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.into());
  own.is_absolute() && (below(own, folder).is_some() || below(&real(own), &real(folder)).is_some())
}

fn folder_of(process: &OwnedHandle) -> Option<PathBuf> {
  let arguments = arguments_of(process)?;
  arguments
    .iter()
    .find_map(|argument| argument.strip_prefix(ITS_FOLDER))
    .map(PathBuf::from)
}

fn arguments_of(process: &OwnedHandle) -> Option<Vec<String>> {
  let mut given = vec![0_u64; ROOM.div_ceil(8)];
  let size = size_of_val(&*given) as u32;
  let mut got = 0;
  // SAFETY: the handle is open, and Windows writes no more than `size`. It begins with where in `given` the text stands and how
  // long that is.
  let mut line = unsafe {
    if NtQueryInformationProcess(
      process.as_raw_handle(),
      COMMAND_LINE,
      given.as_mut_ptr().cast(),
      size,
      &mut got,
    ) < 0
    {
      return None;
    }
    let text = &*given.as_ptr().cast::<UNICODE_STRING>();
    if text.Buffer.is_null() {
      return None;
    }
    from_raw_parts(text.Buffer, usize::from(text.Length) / 2).to_vec()
  };
  line.push(0);
  let mut many = 0;
  // SAFETY: `line` ends with a zero. What comes back are as many texts as it says, each with a zero at its end, in one piece that
  // is freed once they are read.
  unsafe {
    let all = CommandLineToArgvW(line.as_ptr(), &mut many);
    if all.is_null() {
      return None;
    }
    let texts = from_raw_parts(all, usize::try_from(many).unwrap_or_default());
    let read = texts.iter().map(|text| {
      let length = (0..).take_while(|at| *text.add(*at) != 0).count();
      String::from_utf16_lossy(from_raw_parts(*text, length))
    });
    let read = read.collect();
    LocalFree(all.cast());
    Some(read)
  }
}
