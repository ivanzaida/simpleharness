//! Starts a program that stays when we go.

use std::ffi::{OsStr, OsString};
use std::io;
use std::iter::repeat_n;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, WAIT_OBJECT_0};
use windows_sys::Win32::System::JobObjects::IsProcessInJob;
use windows_sys::Win32::System::Threading::{
  CREATE_BREAKAWAY_FROM_JOB, CREATE_NO_WINDOW, CreateProcessW, GetExitCodeProcess, PROCESS_CREATION_FLAGS,
  PROCESS_INFORMATION, STARTUPINFOW, WaitForSingleObject,
};

use super::person::check;

/// A program that goes its own way. Dropping this does not end it.
pub struct Started(OwnedHandle);

impl Started {
  /// The code it ended with, `None` while it runs.
  pub fn exit(&self) -> Option<u32> {
    let mut code = 0;
    // SAFETY: the handle is open.
    unsafe {
      let ended = WaitForSingleObject(self.0.as_raw_handle(), 0) == WAIT_OBJECT_0;
      (ended && GetExitCodeProcess(self.0.as_raw_handle(), &mut code) != 0).then_some(code)
    }
  }

  fn is_in_job(&self) -> bool {
    let mut is_in_job = 0;
    // SAFETY: the process is open. Without a job it is asked about any.
    unsafe { IsProcessInJob(self.0.as_raw_handle(), null_mut(), &mut is_in_job) };
    is_in_job != 0
  }
}

/// Starts a program in this folder, with no handle of ours and no console window.
///
/// Whoever started the window, such as a terminal, can have put it into a job that ends everything in it at once. The
/// program leaves that job if it may. If not, it is started inside: it outlives a window that crashes all the same, but
/// not whoever owns the job.
///
/// The standard library passes handles on with every program it starts, so this asks Windows itself.
pub fn start(program: &Path, arguments: &[OsString], folder: &Path) -> io::Result<Started> {
  let command = command_line(program, arguments)?;
  let started = match create(program, &command, folder, CREATE_BREAKAWAY_FROM_JOB) {
    // What a job says that does not let go of anything.
    Err(error) if error.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32) => create(program, &command, folder, 0)?,
    started => started?,
  };
  // It can also have left one job and still be in another around it.
  if started.is_in_job() {
    tracing::warn!("the runner is in the job of whoever started the window, and ends together with that");
  }
  Ok(started)
}

fn create(program: &Path, command: &[u16], folder: &Path, flags: PROCESS_CREATION_FLAGS) -> io::Result<Started> {
  let (program, folder) = (wide(program.as_os_str())?, wide(folder.as_os_str())?);
  // Windows may write into this one.
  let mut command = command.to_vec();
  let startup = STARTUPINFOW {
    cb: size_of::<STARTUPINFOW>() as u32,
    ..Default::default()
  };
  let mut made = PROCESS_INFORMATION::default();
  // SAFETY: every text ends with a zero, and all of it lives until the call is over. The two handles are ours to close.
  unsafe {
    check(CreateProcessW(
      program.as_ptr(),
      command.as_mut_ptr(),
      null(),
      null(),
      0,
      flags | CREATE_NO_WINDOW,
      null(),
      folder.as_ptr(),
      &startup,
      &mut made,
    ))?;
    drop(OwnedHandle::from_raw_handle(made.hThread));
    Ok(Started(OwnedHandle::from_raw_handle(made.hProcess)))
  }
}

fn wide(text: &OsStr) -> io::Result<Vec<u16>> {
  let mut wide: Vec<u16> = text.encode_wide().collect();
  if wide.contains(&0) {
    return Err(io::ErrorKind::InvalidInput.into());
  }
  wide.push(0);
  Ok(wide)
}

/// The program and its arguments as one line, which every program takes apart again by the same rules: quotes hold an
/// argument together, and backslashes count only in front of a quote.
fn command_line(program: &Path, arguments: &[OsString]) -> io::Result<Vec<u16>> {
  const QUOTE: u16 = b'"' as u16;
  const BACKSLASH: u16 = b'\\' as u16;
  let mut line = Vec::new();
  for argument in [program.as_os_str()]
    .into_iter()
    .chain(arguments.iter().map(OsString::as_os_str))
  {
    if !line.is_empty() {
      line.push(b' '.into());
    }
    line.push(QUOTE);
    let mut backslashes = 0;
    for unit in wide(argument)? {
      if unit == 0 {
        break;
      }
      if unit == QUOTE {
        line.extend(repeat_n(BACKSLASH, backslashes + 1));
      }
      backslashes = if unit == BACKSLASH { backslashes + 1 } else { 0 };
      line.push(unit);
    }
    line.extend(repeat_n(BACKSLASH, backslashes));
    line.push(QUOTE);
  }
  line.push(0);
  Ok(line)
}

#[cfg(test)]
mod tests {
  use windows_sys::Win32::Foundation::LocalFree;
  use windows_sys::Win32::UI::Shell::CommandLineToArgvW;

  use super::*;

  #[test]
  fn runner_gets_its_arguments_as_they_were() {
    let arguments = [
      "",
      "two words",
      r"C:\a folder\",
      r#"a \"quoted\" one\\"#,
      r#"\""#,
      "ein Gr\u{fc}\u{df} \u{1f44b}",
    ];
    let line = command_line(
      Path::new(r"C:\Program Files\runner.exe"),
      &arguments.map(OsString::from),
    )
    .unwrap();
    let mut count = 0;
    let read: Vec<String> = unsafe {
      let texts = CommandLineToArgvW(line.as_ptr(), &mut count);
      let text = |at| {
        let text: *mut u16 = *texts.add(at);
        let length = (0..).take_while(|&at| *text.add(at) != 0).count();
        String::from_utf16(std::slice::from_raw_parts(text, length)).unwrap()
      };
      let read = (0..count as usize).map(text).collect();
      LocalFree(texts.cast());
      read
    };
    assert_eq!(read[0], r"C:\Program Files\runner.exe");
    assert_eq!(read[1..], arguments);
    assert!(command_line(Path::new("runner.exe"), &["cut\0off".into()]).is_err());
  }
}
