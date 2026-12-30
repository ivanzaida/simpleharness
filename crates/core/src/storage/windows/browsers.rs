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

use simpleharness_link::data_folder::BROWSER;

use crate::storage::below;
use crate::storage::browsers::Browsers;
use crate::update::processes;

const ENGINE: &str = "msedgewebview2.exe";
/// WebView2 makes it in the folder that it is given.
const ITS_PROFILE: &str = "EBWebView";
const SAYS_ITS_PROFILE: &str = "--user-data-dir=";
const COMMAND_LINE: i32 = 60;
/// The longest that Windows starts a program with, and what stands before it.
const ROOM: usize = 2 * 32_768 + size_of::<UNICODE_STRING>();

#[link(name = "ntdll")]
unsafe extern "system" {
  fn NtQueryInformationProcess(process: HANDLE, what: i32, into: *mut c_void, length: u32, written: *mut u32) -> i32;
}

enum Whose {
  Ours,
  Another,
}

pub fn browsers_in(folder: &Path) -> io::Result<Browsers> {
  let mut found = Browsers::default();
  for (_, whose) in all_in(folder, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE)? {
    match whose {
      Whose::Ours => found.is_ours = true,
      Whose::Another => found.is_of_another = true,
    }
  }
  Ok(found)
}

pub fn ends_our_browser(folder: &Path) -> io::Result<()> {
  let rights = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE;
  for (process, whose) in all_in(folder, rights)? {
    if let Whose::Ours = whose {
      // SAFETY: the handle is open. It is the one whose folder was looked at, whoever has its number by now.
      unsafe { TerminateProcess(process.as_raw_handle(), 1) };
    }
  }
  Ok(())
}

/// A browser says the folder of its profile, and so do the programs that it starts itself. One that cannot be asked belongs to
/// somebody else.
fn all_in(folder: &Path, rights: u32) -> io::Result<Vec<(OwnedHandle, Whose)>> {
  let ours = folder.join(BROWSER).join(ITS_PROFILE);
  let real = fs::canonicalize(folder).unwrap_or_else(|_| folder.into());
  let (mut all, mut room) = (Vec::new(), vec![0_u64; ROOM.div_ceil(8)]);
  for process in processes()? {
    // SAFETY: a handle that is not null is ours to close.
    let handle = unsafe {
      let handle = OpenProcess(rights, 0, process.number);
      if handle.is_null() {
        continue;
      }
      OwnedHandle::from_raw_handle(handle)
    };
    // SAFETY: the handle is open.
    let has_ended = unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) } == WAIT_OBJECT_0;
    let Some(profile) = profile_of(&handle, &mut room).filter(|_| !has_ended) else {
      continue;
    };
    let is_exactly = below(&profile, &ours).is_some_and(|rest| rest.as_os_str().is_empty());
    if is_exactly && process.name.eq_ignore_ascii_case(ENGINE) {
      all.push((handle, Whose::Ours));
    } else if is_within(&profile, folder, &real) {
      all.push((handle, Whose::Another));
    }
  }
  Ok(all)
}

fn is_within(profile: &Path, folder: &Path, real: &Path) -> bool {
  let leads_there = || fs::canonicalize(profile).is_ok_and(|profile| below(&profile, real).is_some());
  profile.is_absolute() && (below(profile, folder).is_some() || leads_there())
}

fn profile_of(process: &OwnedHandle, room: &mut [u64]) -> Option<PathBuf> {
  let arguments = arguments_of(process, room)?;
  arguments
    .iter()
    .find_map(|argument| argument.strip_prefix(SAYS_ITS_PROFILE))
    .map(PathBuf::from)
}

fn arguments_of(process: &OwnedHandle, given: &mut [u64]) -> Option<Vec<String>> {
  let size = size_of_val(given) as u32;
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
