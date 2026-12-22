//! Starts a program that stays when we go.

use std::ffi::{OsStr, OsString, c_void};
use std::io;
use std::iter::repeat_n;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, WAIT_OBJECT_0};
use windows_sys::Win32::System::JobObjects::IsProcessInJob;
use windows_sys::Win32::System::Threading::{
  CREATE_BREAKAWAY_FROM_JOB, CREATE_NO_WINDOW, CREATE_SUSPENDED, CreateProcessW, DeleteProcThreadAttributeList,
  EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess, InitializeProcThreadAttributeList, OpenProcess,
  PROC_THREAD_ATTRIBUTE_PARENT_PROCESS, PROCESS_CREATE_PROCESS, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION,
  PROCESS_QUERY_LIMITED_INFORMATION, ResumeThread, STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute,
  WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId};

use super::person::{check, me, runs};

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
}

/// Starts a program in this folder, with no handle of ours, no console window, and in no job of ours: whoever started the
/// window, such as a terminal, can have put it into a job that ends everything in it together with the window.
///
/// The standard library passes handles on with every program it starts, so this asks Windows itself.
pub fn start(program: &Path, arguments: &[OsString], folder: &Path) -> io::Result<Started> {
  let command = command_line(program, arguments)?;
  let create = |flags, parent: Option<&OwnedHandle>| Suspended::create(program, &command, folder, flags, parent);
  match create(CREATE_BREAKAWAY_FROM_JOB, None) {
    Ok(child) if !child.is_in_job()? => return child.resume(),
    // A job can let go of nothing, or be in another one that does not.
    Ok(_) => {}
    Err(error) if error.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32) => {}
    Err(error) => return Err(error),
  }
  // What the desktop starts is in no job of ours.
  if let Some(desktop) = desktop() {
    match create(0, Some(&desktop)) {
      Ok(child) => return child.resume(),
      Err(error) => tracing::warn!(%error, "the desktop could not start the runner"),
    }
  }
  tracing::warn!("the runner is in a job with the window, and may end together with it");
  create(0, None)?.resume()
}

/// The program that shows the desktop, if it runs for the same person. What it starts runs for the person it does.
fn desktop() -> Option<OwnedHandle> {
  // SAFETY: these take any window and any number, and the handle is ours to close if there is one.
  let desktop = unsafe {
    let mut number = 0;
    GetWindowThreadProcessId(GetShellWindow(), &mut number);
    let process = OpenProcess(PROCESS_CREATE_PROCESS | PROCESS_QUERY_LIMITED_INFORMATION, 0, number);
    (!process.is_null()).then(|| OwnedHandle::from_raw_handle(process))?
  };
  (runs(desktop.as_handle()).ok()? == me().ok()?).then_some(desktop)
}

/// A program that has not begun yet. If it is dropped, it never does.
struct Suspended {
  process: Option<OwnedHandle>,
  thread: OwnedHandle,
}

impl Suspended {
  fn create(
    program: &Path,
    command: &[u16],
    folder: &Path,
    flags: PROCESS_CREATION_FLAGS,
    parent: Option<&OwnedHandle>,
  ) -> io::Result<Self> {
    let (program, folder) = (wide(program.as_os_str())?, wide(folder.as_os_str())?);
    // Windows may write into this one.
    let mut command = command.to_vec();
    let flags = flags | CREATE_NO_WINDOW | CREATE_SUSPENDED | EXTENDED_STARTUPINFO_PRESENT;
    let parent = parent.map(|parent| parent.as_raw_handle());
    let attributes = parent.as_ref().map(Attributes::with_parent).transpose()?;
    let mut startup = STARTUPINFOEXW::default();
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.lpAttributeList = attributes.as_ref().map_or(null_mut(), Attributes::list);
    let mut made = PROCESS_INFORMATION::default();
    // SAFETY: every text ends with a zero, and all of it lives until the call is over. The two handles are ours to close.
    unsafe {
      check(CreateProcessW(
        program.as_ptr(),
        command.as_mut_ptr(),
        null(),
        null(),
        0,
        flags,
        null(),
        folder.as_ptr(),
        &startup.StartupInfo,
        &mut made,
      ))?;
      Ok(Self {
        process: Some(OwnedHandle::from_raw_handle(made.hProcess)),
        thread: OwnedHandle::from_raw_handle(made.hThread),
      })
    }
  }

  fn is_in_job(&self) -> io::Result<bool> {
    let mut is_in_job = 0;
    if let Some(process) = &self.process {
      // SAFETY: the process is open. Without a job it is asked about any.
      check(unsafe { IsProcessInJob(process.as_raw_handle(), null_mut(), &mut is_in_job) })?;
    }
    Ok(is_in_job != 0)
  }

  fn resume(mut self) -> io::Result<Started> {
    // SAFETY: the thread is open.
    if unsafe { ResumeThread(self.thread.as_raw_handle()) } == u32::MAX {
      return Err(io::Error::last_os_error());
    }
    let process = self.process.take().ok_or(io::ErrorKind::NotFound)?;
    Ok(Started(process))
  }
}

impl Drop for Suspended {
  fn drop(&mut self) {
    if let Some(process) = &self.process {
      // SAFETY: the process is open, and it has done nothing yet.
      unsafe { TerminateProcess(process.as_raw_handle(), 1) };
    }
  }
}

/// What a program is started with beside the usual.
struct Attributes(Vec<usize>);

impl Attributes {
  /// Lets another program be the parent. The handle has to stay where it is until the program was started.
  fn with_parent(parent: &*mut c_void) -> io::Result<Self> {
    let mut size = 0;
    // SAFETY: without memory it only says how much it needs. That much is given then, and `Drop` clears it up.
    unsafe {
      InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut size);
      let mut memory = vec![0usize; size.div_ceil(size_of::<usize>())];
      check(InitializeProcThreadAttributeList(
        memory.as_mut_ptr().cast(),
        1,
        0,
        &mut size,
      ))?;
      let attributes = Self(memory);
      check(UpdateProcThreadAttribute(
        attributes.list(),
        0,
        PROC_THREAD_ATTRIBUTE_PARENT_PROCESS as usize,
        (&raw const *parent).cast(),
        size_of_val(parent),
        null_mut(),
        null(),
      ))?;
      Ok(attributes)
    }
  }

  fn list(&self) -> *mut c_void {
    self.0.as_ptr().cast_mut().cast()
  }
}

impl Drop for Attributes {
  fn drop(&mut self) {
    // SAFETY: it was initialized when this was made.
    unsafe { DeleteProcThreadAttributeList(self.list()) };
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
  use std::io::Read;
  use std::sync::mpsc;
  use std::thread;
  use std::time::Duration;

  use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, LocalFree, SetHandleInformation};
  use windows_sys::Win32::UI::Shell::CommandLineToArgvW;

  use super::*;

  /// Ends the program of a test when the test is over.
  struct Ended(Started);

  impl Drop for Ended {
    fn drop(&mut self) {
      unsafe { TerminateProcess(self.0.0.as_raw_handle(), 1) };
    }
  }

  #[test]
  fn runner_gets_no_handle_of_the_window() {
    let (mut reader, writer) = io::pipe().unwrap();
    check(unsafe { SetHandleInformation(writer.as_raw_handle(), HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) }).unwrap();
    // It waits for somebody to type something. As a child of ours, and in our job, so that it cannot stay behind.
    let program = Path::new(r"C:\Windows\System32\cmd.exe");
    let command = command_line(program, &["/k".into()]).unwrap();
    let child = Suspended::create(program, &command, Path::new(r"C:\"), 0, None).unwrap();
    let child = Ended(child.resume().unwrap());
    drop(writer);
    // Reading only comes back when nobody holds the other end.
    let (done, read) = mpsc::channel();
    thread::spawn(move || done.send(reader.read(&mut [0]).unwrap()));
    assert_eq!(read.recv_timeout(Duration::from_secs(30)), Ok(0));
    assert_eq!(child.0.exit(), None);
  }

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
