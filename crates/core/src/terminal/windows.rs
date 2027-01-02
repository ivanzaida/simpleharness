use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString, c_void};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};
use std::{mem, ptr, thread};

use simpleharness_link::terminal::Size;
use simpleharness_link::told;
use simpleharness_link::told::{Told, without_number};
use windows::Win32::System::Diagnostics::ToolHelp::{
  CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::Foundation::{
  CloseHandle, ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, FILETIME, HANDLE, UNICODE_STRING, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::Console::{
  COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON, ResizePseudoConsole, SetConsoleCtrlHandler,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
  CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
  GetExitCodeProcess, GetProcessTimes, InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST, OpenProcess,
  PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, PROCESS_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
  PROCESS_TERMINATE, STARTF_USESTDHANDLES, STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute,
  WaitForSingleObject,
};

use super::{Program, Shell, StartError, Started};
use crate::process::system::outside_our_job;
use crate::process::{find, too_deep};

const PIPE: u32 = 256 * 1024;
const LONGEST_END: Duration = Duration::from_secs(5);
const PAUSE: Duration = Duration::from_millis(20);
const ENDED_BY_US: u32 = 1;

pub fn is_possible() -> bool {
  true
}

/// PowerShell 5.1 takes its first folder for a pattern, and a profile can go to another one.
const IN_ITS_FOLDER: &str = "Set-Location -LiteralPath ([Environment]::CurrentDirectory)";

fn shell_of_the_person() -> Shell {
  let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
  let old = || Path::new(&windows).join("System32\\WindowsPowerShell\\v1.0\\powershell.exe");
  Shell {
    program: find("pwsh").unwrap_or_else(|_| old()),
    arguments: ["-NoLogo", "-NoExit", "-Command", IN_ITS_FOLDER]
      .map(OsString::from)
      .into(),
    name: "PowerShell".into(),
  }
}

/// Dropping it ends what is left.
pub struct Console {
  shell: Arc<Process>,
  shell_number: u32,
  pseudo: Mutex<Option<Pseudo>>,
  size: Mutex<Size>,
  /// The program of Windows that is the console. As long as it is held, no other gets its number.
  host: OnceLock<(u32, Process)>,
}

struct Pseudo(HPCON);

// SAFETY: the calls that take it may come from any thread, and the mutex around it lets in one at a time.
unsafe impl Send for Pseudo {}

pub struct Ending(Arc<Process>);

impl Ending {
  pub fn wait(self) -> Option<i32> {
    self.0.wait(None);
    self.0.code()
  }
}

/// How a program has ended, which only somebody who has held it before can ask.
#[derive(Clone)]
pub struct Held(Option<Arc<Process>>);

impl Held {
  pub fn code(&self) -> Option<i32> {
    self.0.as_ref()?.code()
  }
}

pub fn start(
  shell: Option<Shell>,
  folder: &Path,
  environment: &[(OsString, OsString)],
  size: Size,
) -> Result<Started, StartError> {
  if !folder.is_dir() {
    return Err(StartError::FolderGone);
  }
  let shell = shell.unwrap_or_else(shell_of_the_person);
  let (its_input, input) = pipe()?;
  let (output, its_output) = pipe()?;
  // Whoever starts us in a group of its own has us ignore Ctrl+C, and the shell with all in it would inherit that.
  // SAFETY: no function is given.
  unsafe { SetConsoleCtrlHandler(None, 0) };
  // What ends with us would take along the programs with a window, and without its host nobody would end the others.
  let (pseudo, process, number) = outside_our_job(|| {
    let mut pseudo = HPCON::default();
    // SAFETY: both handles are open during the call, which makes copies of its own.
    let made = unsafe {
      CreatePseudoConsole(
        coord(size),
        its_input.as_raw_handle(),
        its_output.as_raw_handle(),
        0,
        &raw mut pseudo,
      )
    };
    succeeded(made)?;
    match launch(&shell, folder, environment, pseudo) {
      Ok((process, number)) => Ok((pseudo, process, number)),
      Err(error) => {
        // SAFETY: it is ours, and nobody else has it.
        unsafe { ClosePseudoConsole(pseudo) };
        Err(error)
      }
    }
  })
  .map_err(|error| match too_deep(folder, &error) {
    Some(too_deep) => StartError::Failed(too_deep.told()),
    None => StartError::Failed(not_started(&shell, &error)),
  })?;
  let process = Arc::new(process);
  let console = Console {
    shell: process.clone(),
    shell_number: number,
    pseudo: Mutex::new(Some(Pseudo(pseudo))),
    size: Mutex::new(size),
    host: OnceLock::new(),
  };
  Ok(Started {
    console,
    shell: shell.name,
    output: output.into(),
    input: input.into(),
    ending: Ending(process),
  })
}

fn not_started(shell: &Shell, error: &io::Error) -> Told {
  let file = shell.program.file_name().unwrap_or(shell.program.as_os_str());
  // Windows leaves it to us to fill in the program.
  let why = without_number(&error.to_string()).replace("%1", &file.to_string_lossy());
  let program = shell.program.display().to_string();
  told!("terminal.not_started", shell = &shell.name, program, why).whole()
}

impl Console {
  /// Whether the console prints its whole screen again after this.
  pub fn resize(&self, size: Size) -> io::Result<bool> {
    let mut now = self.size.lock().unwrap_or_else(PoisonError::into_inner);
    let pseudo = self.pseudo();
    let Some(Pseudo(pseudo)) = pseudo.as_ref().filter(|_| *now != size && !self.shell.is_over()) else {
      return Ok(false);
    };
    // SAFETY: it is closed only by whoever takes it out of the mutex that is held here.
    succeeded(unsafe { ResizePseudoConsole(*pseudo, coord(size)) })?;
    *now = size;
    Ok(true)
  }

  pub fn running(&self) -> io::Result<Vec<Program>> {
    let all = self.attached()?;
    let others = all.into_iter().filter(|program| program.number != self.shell_number);
    Ok(others.collect())
  }

  /// An error names what is still there after the time that this has. It names nothing if that is not known.
  pub fn end(&self) -> Result<(), Vec<Program>> {
    let until = Instant::now() + LONGEST_END;
    // Once the shell is gone nobody can ask it any more.
    let _ = self.host();
    self.shell.end();
    while Instant::now() < until && !self.ends_those_left() {
      thread::sleep(PAUSE);
    }
    let pseudo = self.pseudo().take();
    if let Some(Pseudo(pseudo)) = pseudo {
      // Before Windows 11 24H2 it comes back only once the console is gone, and that one waits until all it prints is read.
      // SAFETY: it was taken out, so nobody else has it.
      let closing = thread::spawn(move || unsafe { ClosePseudoConsole(pseudo) });
      while !closing.is_finished() && Instant::now() < until {
        thread::sleep(PAUSE);
      }
    }
    // One that was just about to begin can have come since.
    loop {
      let is_empty = self.ends_those_left();
      let host = self.host.get().filter(|(_, host)| !host.is_over());
      if is_empty && host.is_none() {
        return Ok(());
      }
      if Instant::now() > until {
        if let Some((_, host)) = host {
          host.end();
        }
        return match is_empty {
          true => Ok(()),
          false => Err(self.attached().unwrap_or_default()),
        };
      }
      thread::sleep(PAUSE);
    }
  }

  fn ends_those_left(&self) -> bool {
    self.shell.end();
    if self.host.get().is_none() {
      return self.shell.is_over();
    }
    let Ok(left) = self.attached() else { return false };
    for program in &left {
      program.held.end();
    }
    left.is_empty() && self.shell.is_over()
  }

  fn pseudo(&self) -> MutexGuard<'_, Option<Pseudo>> {
    self.pseudo.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn host(&self) -> io::Result<u32> {
    if let Some((number, _)) = self.host.get() {
      return Ok(*number);
    }
    let number = self.shell.host()?.ok_or(io::ErrorKind::NotFound)?;
    // All that is in it will be ended, so it must be the one that was made here and never that of somebody else.
    let is_ours = Process::open(std::process::id())?.host()? == Some(number);
    let starter = list()?.get(&number).map(|host| host.starter);
    if is_ours || starter != Some(std::process::id()) {
      return Err(io::ErrorKind::NotFound.into());
    }
    let host = Process::open(number)?;
    Ok(self.host.get_or_init(|| (number, host)).0)
  }

  fn attached(&self) -> io::Result<Vec<Program>> {
    let host = self.host()?;
    let listed = list()?;
    let mut all = Vec::new();
    let mut began = BTreeMap::new();
    for (number, Listed { name, starter }) in &listed {
      if *number == host {
        continue;
      }
      let process = match Process::open(*number) {
        Ok(process) => process,
        // It has ended meanwhile.
        Err(error) if error.raw_os_error() == Some(ERROR_INVALID_PARAMETER as i32) => continue,
        Err(_) => {
          all.push((*number, name, *starter, None));
          continue;
        }
      };
      if process.is_over() {
        continue;
      }
      began.insert(*number, process.began().unwrap_or_default());
      match process.host() {
        Ok(of) if of == Some(host) => all.push((*number, name, *starter, Some(process))),
        Ok(_) => {}
        Err(_) if process.is_over() => {}
        Err(_) => all.push((*number, name, *starter, None)),
      }
    }
    // Of one that says nothing it is known only who has started it.
    let known: Vec<_> = all.iter().filter(|one| one.3.is_some()).map(|one| one.0).collect();
    all.retain(|(_, _, starter, process)| process.is_some() || known.contains(starter));
    let programs = all.into_iter().map(|(number, name, starter, process)| {
      let since = began.get(&number).copied().unwrap_or_default();
      let is_starter = |starter: &u32| began.get(starter).is_some_and(|began| *began <= since);
      let command = process.as_ref().and_then(Process::command);
      Program {
        number,
        starter: Some(starter).filter(is_starter),
        command: command.unwrap_or_else(|| name.clone()),
        since: milliseconds(since),
        held: Held(process.map(Arc::new)),
      }
    });
    Ok(programs.collect())
  }
}

impl Drop for Console {
  fn drop(&mut self) {
    if let Err(left) = self.end() {
      tracing::warn!(left = left.len(), "programs of a terminal do not end");
    }
  }
}

/// Of a runner before this one. Whatever has another beginning has only got the same number.
pub fn end_left(number: u32, since: u64) -> bool {
  let Ok(process) = Process::open(number) else {
    return true;
  };
  if process.is_over() || process.began().is_none_or(|began| milliseconds(began) != since) {
    return true;
  }
  process.end();
  process.wait(Some(LONGEST_END));
  process.is_over()
}

impl Held {
  fn end(&self) {
    if let Some(process) = &self.0 {
      process.end();
    }
  }
}

struct Process(OwnedHandle);

impl Process {
  fn open(number: u32) -> io::Result<Self> {
    let open = |rights| {
      // SAFETY: the call borrows nothing, and only a handle that is open gets an owner.
      let handle = unsafe { OpenProcess(rights, 0, number) };
      match handle.is_null() {
        true => Err(io::Error::last_os_error()),
        false => Ok(Self(unsafe { OwnedHandle::from_raw_handle(handle) })),
      }
    };
    const LOOK: u32 = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
    match open(LOOK | PROCESS_TERMINATE) {
      // One with more rights than we have can be looked at, and not ended.
      Err(error) if error.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32) => open(LOOK),
      opened => opened,
    }
  }

  fn handle(&self) -> HANDLE {
    self.0.as_raw_handle()
  }

  /// `None` is without an end to the waiting.
  fn wait(&self, at_most: Option<Duration>) -> bool {
    let most = at_most.map_or(u32::MAX, |most| most.as_millis() as u32);
    // SAFETY: the handle is open for as long as `self` is there.
    unsafe { WaitForSingleObject(self.handle(), most) != WAIT_TIMEOUT }
  }

  fn is_over(&self) -> bool {
    self.wait(Some(Duration::ZERO))
  }

  fn end(&self) {
    // It fails for one that has ended, and for one that we may not end. The next look tells them apart.
    // SAFETY: as above.
    unsafe { TerminateProcess(self.handle(), ENDED_BY_US) };
  }

  fn code(&self) -> Option<i32> {
    let mut code = 0;
    // SAFETY: as above, and `code` lives until the call is over.
    let done = unsafe { GetExitCodeProcess(self.handle(), &raw mut code) };
    (done != 0 && self.is_over()).then_some(code.cast_signed())
  }

  /// In steps of 100 nanoseconds since 1601.
  fn began(&self) -> Option<u64> {
    let mut times = [FILETIME::default(); 4];
    let [began, ended, kernel, user] = &mut times;
    // SAFETY: the handle is open, and all four live until the call is over.
    let done = unsafe { GetProcessTimes(self.handle(), began, ended, kernel, user) };
    (done != 0).then(|| u64::from(times[0].dwHighDateTime) << 32 | u64::from(times[0].dwLowDateTime))
  }

  /// The number of the console in which it works, and `None` if it is in none. In its first moment, and if it has a window for
  /// good, a program has the number of its starter there, without the mark.
  fn host(&self) -> io::Result<Option<u32>> {
    const PROCESS_CONSOLE_HOST_PROCESS: i32 = 49;
    const IS_CONSOLE: usize = 0b01;
    const MARKS: usize = 0b11;
    let mut host = 0_usize;
    // SAFETY: the handle is open, and `host` has the size that is given.
    let status = unsafe {
      NtQueryInformationProcess(
        self.handle(),
        PROCESS_CONSOLE_HOST_PROCESS,
        (&raw mut host).cast(),
        size_of::<usize>() as u32,
        ptr::null_mut(),
      )
    };
    match status {
      0.. if host & IS_CONSOLE == 0 => Ok(None),
      0.. => Ok(u32::try_from(host & !MARKS).ok().filter(|host| *host != 0)),
      status => Err(io::Error::other(format!("status {status:#x}"))),
    }
  }

  fn command(&self) -> Option<String> {
    const PROCESS_COMMAND_LINE_INFORMATION: i32 = 60;
    const LONGEST: usize = 64 * 1024 + 64;
    // Of `u64`, for what comes begins with a pointer.
    let mut buffer = vec![0_u64; LONGEST / 8];
    // SAFETY: the handle is open, and the buffer has the size that is given.
    let status = unsafe {
      NtQueryInformationProcess(
        self.handle(),
        PROCESS_COMMAND_LINE_INFORMATION,
        buffer.as_mut_ptr().cast(),
        LONGEST as u32,
        ptr::null_mut(),
      )
    };
    if status < 0 {
      return None;
    }
    // SAFETY: after success it begins with this, whose text lies in the same buffer.
    let command = unsafe {
      let text = &*buffer.as_ptr().cast::<UNICODE_STRING>();
      if text.Buffer.is_null() {
        return None;
      }
      std::slice::from_raw_parts(text.Buffer, usize::from(text.Length) / 2)
    };
    let command = String::from_utf16_lossy(command).trim().to_owned();
    (!command.is_empty()).then_some(command)
  }
}

#[link(name = "ntdll")]
unsafe extern "system" {
  fn NtQueryInformationProcess(process: HANDLE, what: i32, to: *mut c_void, size: u32, needed: *mut u32) -> i32;
}

struct Listed {
  name: String,
  starter: u32,
}

fn list() -> io::Result<BTreeMap<u32, Listed>> {
  // SAFETY: the snapshot is closed by its owner, and `entry` has the size that it says.
  unsafe {
    let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
    let _closes = OwnedHandle::from_raw_handle(snapshot.0);
    let mut entry = PROCESSENTRY32W {
      dwSize: size_of::<PROCESSENTRY32W>() as u32,
      ..PROCESSENTRY32W::default()
    };
    let mut all = BTreeMap::new();
    Process32FirstW(snapshot, &raw mut entry)?;
    loop {
      let length = entry.szExeFile.iter().position(|unit| *unit == 0);
      let name = &entry.szExeFile[..length.unwrap_or(entry.szExeFile.len())];
      let listed = Listed {
        name: String::from_utf16_lossy(name),
        starter: entry.th32ParentProcessID,
      };
      all.insert(entry.th32ProcessID, listed);
      if let Err(end) = Process32NextW(snapshot, &raw mut entry) {
        let is_the_end = end.code() == windows::Win32::Foundation::ERROR_NO_MORE_FILES.to_hresult();
        return if is_the_end { Ok(all) } else { Err(end.into()) };
      }
    }
  }
}

fn milliseconds(since_1601: u64) -> u64 {
  const FROM_1601_TO_1970: u64 = 11_644_473_600_000;
  (since_1601 / 10_000).saturating_sub(FROM_1601_TO_1970)
}

fn coord(size: Size) -> COORD {
  let side = |cells: u16| i16::try_from(cells).unwrap_or(i16::MAX).max(1);
  COORD {
    X: side(size.columns),
    Y: side(size.rows),
  }
}

fn succeeded(result: i32) -> io::Result<()> {
  match result {
    0.. => Ok(()),
    failed => Err(windows::core::Error::from_hresult(windows::core::HRESULT(failed)).into()),
  }
}

/// The end for reading comes first.
fn pipe() -> io::Result<(OwnedHandle, OwnedHandle)> {
  let (mut read, mut write) = (ptr::null_mut(), ptr::null_mut());
  // SAFETY: after success both are open and nobody else has them. No child inherits them.
  unsafe {
    match CreatePipe(&raw mut read, &raw mut write, ptr::null(), PIPE) {
      0 => Err(io::Error::last_os_error()),
      _ => Ok((OwnedHandle::from_raw_handle(read), OwnedHandle::from_raw_handle(write))),
    }
  }
}

struct Attributes(Vec<u64>);

impl Attributes {
  fn with(pseudo: HPCON) -> io::Result<Self> {
    let mut size = 0;
    // SAFETY: without a list it only says how large one is.
    unsafe { InitializeProcThreadAttributeList(ptr::null_mut(), 1, 0, &raw mut size) };
    let mut list = vec![0; size.div_ceil(8)];
    // SAFETY: the list has the size that was asked for.
    if unsafe { InitializeProcThreadAttributeList(list.as_mut_ptr().cast(), 1, 0, &raw mut size) } == 0 {
      return Err(io::Error::last_os_error());
    }
    let mut list = Self(list);
    // SAFETY: for this attribute the value is the handle itself and not where it lies.
    let set = unsafe {
      UpdateProcThreadAttribute(
        list.pointer(),
        0,
        PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
        pseudo as *const c_void,
        size_of::<HPCON>(),
        ptr::null_mut(),
        ptr::null(),
      )
    };
    match set {
      0 => Err(io::Error::last_os_error()),
      _ => Ok(list),
    }
  }

  fn pointer(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
    self.0.as_mut_ptr().cast()
  }
}

impl Drop for Attributes {
  fn drop(&mut self) {
    // SAFETY: it was initialized, or there would be none.
    unsafe { DeleteProcThreadAttributeList(self.pointer()) };
  }
}

fn launch(
  shell: &Shell,
  folder: &Path,
  environment: &[(OsString, OsString)],
  pseudo: HPCON,
) -> io::Result<(Process, u32)> {
  let mut attributes = Attributes::with(pseudo)?;
  let mut startup = STARTUPINFOEXW::default();
  startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
  // With none of its own, or else it would get ours if they are no console, as in a test.
  startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
  startup.lpAttributeList = attributes.pointer();
  let program = with_end(shell.program.as_os_str());
  let mut line = with_end(&command_line(&shell.program, &shell.arguments));
  let (folder, environment) = (with_end(folder.as_os_str()), block(environment));
  let mut process: PROCESS_INFORMATION = unsafe { mem::zeroed() };
  // SAFETY: every text ends with a zero, the environment with two, and all of it lives until the call is over.
  let done = unsafe {
    CreateProcessW(
      program.as_ptr(),
      line.as_mut_ptr(),
      ptr::null(),
      ptr::null(),
      0,
      EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
      environment.as_ptr().cast(),
      folder.as_ptr(),
      (&raw const startup).cast(),
      &raw mut process,
    )
  };
  if done == 0 {
    return Err(io::Error::last_os_error());
  }
  // SAFETY: both are open, and nobody else has them.
  unsafe {
    CloseHandle(process.hThread);
    Ok((
      Process(OwnedHandle::from_raw_handle(process.hProcess)),
      process.dwProcessId,
    ))
  }
}

fn with_end(text: &OsStr) -> Vec<u16> {
  text.encode_wide().chain([0]).collect()
}

/// As the C runtime takes it apart again.
fn command_line(program: &Path, arguments: &[OsString]) -> OsString {
  const QUOTE: u16 = b'"' as u16;
  const BACKSLASH: u16 = b'\\' as u16;
  const SPACE: u16 = b' ' as u16;
  const TAB: u16 = b'\t' as u16;
  let mut line = vec![QUOTE];
  line.extend(program.as_os_str().encode_wide());
  line.push(QUOTE);
  for argument in arguments {
    let units: Vec<u16> = argument.encode_wide().collect();
    let is_plain = !units.is_empty() && !units.iter().any(|unit| [QUOTE, SPACE, TAB].contains(unit));
    line.push(SPACE);
    if is_plain {
      line.extend(units);
      continue;
    }
    line.push(QUOTE);
    let mut backslashes = 0;
    for unit in units {
      match unit {
        BACKSLASH => backslashes += 1,
        QUOTE => {
          line.extend(vec![BACKSLASH; backslashes + 1]);
          backslashes = 0;
        }
        _ => backslashes = 0,
      }
      line.push(unit);
    }
    line.extend(vec![BACKSLASH; backslashes]);
    line.push(QUOTE);
  }
  OsString::from_wide(&line)
}

fn block(environment: &[(OsString, OsString)]) -> Vec<u16> {
  // Windows wants them in this order, and knows each name only once.
  let by_name = environment
    .iter()
    .map(|(name, value)| (name.to_ascii_uppercase(), (name, value)));
  let sorted: BTreeMap<_, _> = by_name.collect();
  let mut block = Vec::new();
  for (name, value) in sorted.into_values() {
    block.extend(name.encode_wide());
    block.push(u16::from(b'='));
    block.extend(value.encode_wide());
    block.push(0);
  }
  if block.is_empty() {
    block.push(0);
  }
  block.push(0);
  block
}

#[cfg(test)]
mod tests {
  use std::path::PathBuf;

  use super::*;

  #[test]
  fn terminal_gives_its_shell_each_argument_as_it_is() {
    let arguments = [
      "plain",
      "",
      "two words",
      r#"a "b" c"#,
      r"ends with \",
      r"a \ b\\",
      r#"\"x"#,
    ]
    .map(OsString::from);
    let line = command_line(&PathBuf::from(r"C:\Program Files\x.exe"), &arguments);
    let expected = r#""C:\Program Files\x.exe" plain "" "two words" "a \"b\" c" "ends with \\" "a \ b\\\\" "\\\"x""#;
    assert_eq!(line, expected);
  }

  #[test]
  fn terminal_environment_has_each_name_once_and_in_order() {
    let all = [("b", "2"), ("Path", "old"), ("A", "1"), ("PATH", "new")];
    let all = all.map(|(name, value)| (name.into(), value.into()));
    assert_eq!(String::from_utf16(&block(&all)).unwrap(), "A=1\0b=2\0PATH=new\0\0");
    assert_eq!(block(&[]), [0, 0]);
  }
}
