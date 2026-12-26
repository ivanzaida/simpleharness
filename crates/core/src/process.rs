use std::ffi::{OsStr, OsString};
use std::io::{self, PipeReader};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::ptr;
use std::thread::JoinHandle;
use std::time::Duration;

use process_wrap::tokio::{ChildWrapper, CommandWrap, CommandWrapper, CreationFlags, JobObject, KillOnDrop};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, ChildStdout, Command};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, sleep_until, timeout, timeout_at};
use tokio_util::task::AbortOnDropHandle;
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_DIRECTORY, HANDLE};
use windows_sys::Win32::System::JobObjects::{
  AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
  JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetThreadPriority, THREAD_PRIORITY_IDLE};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// In units of UTF-16. Windows starts no program in a longer one, as measured on Windows 11.
const LONGEST_FOLDER: usize = 258;
const LONGEST_LINE: usize = 32 * 1024 * 1024;
const KEPT_ERRORS: usize = 8 * 1024;
const LINGER: Duration = Duration::from_secs(5);

#[derive(Debug, thiserror::Error)]
pub enum ProcessError {
  #[error("{}", self.told())]
  NotFound { program: String },
  #[error("{}", self.told())]
  Start { program: String, source: io::Error },
  #[error("{}", self.told())]
  FolderTooDeep { length: usize },
  #[error("{}", self.told())]
  Read { program: String, source: io::Error },
  #[error("{}", self.told())]
  LineTooLong { program: String },
}

impl ProcessError {
  pub fn told(&self) -> Told {
    match self {
      Self::NotFound { program } => told!("program.not_installed", program),
      Self::Start { program, source } => told!("program.not_started", program, why = source),
      Self::FolderTooDeep { length } => {
        told!("program.folder_too_deep", count = LONGEST_FOLDER, length = *length)
      }
      Self::Read { program, source } => told!("program.not_read", program, why = source),
      Self::LineTooLong { program } => told!("program.line_too_long", program),
    }
  }
}

pub fn find(program: &str) -> Result<PathBuf, ProcessError> {
  find_in(program, &std::env::var_os("PATH").unwrap_or_default())
}

pub fn find_in(program: &str, path: &OsStr) -> Result<PathBuf, ProcessError> {
  std::env::split_paths(path)
    // A relative folder would mean the project's own, where anybody can have put a `codex.exe`.
    .filter(|folder| folder.is_absolute())
    .flat_map(|folder| ["exe", "cmd"].map(|ending| folder.join(format!("{program}.{ending}"))))
    .find(|file| file.is_file())
    .ok_or_else(|| ProcessError::NotFound {
      program: program.into(),
    })
}

/// It has no `Debug`: its environment holds keys.
pub struct Launch {
  program: PathBuf,
  folder: PathBuf,
  arguments: Vec<OsString>,
  hidden: Vec<&'static str>,
  environment: Vec<(&'static str, OsString)>,
  input: String,
  input_stays_open: bool,
  linger: Duration,
  memory_of_each: Option<usize>,
}

impl Launch {
  pub fn new(program: PathBuf, folder: &Path) -> Self {
    Self {
      program,
      folder: folder.into(),
      arguments: Vec::new(),
      hidden: Vec::new(),
      environment: Vec::new(),
      input: String::new(),
      input_stays_open: false,
      linger: LINGER,
      memory_of_each: None,
    }
  }

  pub fn arg(mut self, argument: impl Into<OsString>) -> Self {
    self.arguments.push(argument.into());
    self
  }

  pub fn args<A: Into<OsString>>(mut self, arguments: impl IntoIterator<Item = A>) -> Self {
    self.arguments.extend(arguments.into_iter().map(Into::into));
    self
  }

  /// Those set with [`Launch::env`] stay.
  pub fn hide_env(mut self, beginning: &'static str) -> Self {
    self.hidden.push(beginning);
    self
  }

  pub fn env(mut self, name: &'static str, value: impl Into<OsString>) -> Self {
    self.environment.push((name, value.into()));
    self
  }

  /// Where a proxy is set, it would get the requests to our own server, token and all.
  pub fn reach_us_directly(self) -> Self {
    let direct = reach_directly(std::env::var("NO_PROXY").ok());
    self.env("NO_PROXY", direct)
  }

  pub fn input(mut self, input: impl Into<String>) -> Self {
    self.input = input.into();
    self
  }

  /// For a program that ends as soon as nobody can write to it any more. This one has to be ended, or its input closed.
  pub fn keep_input_open(mut self) -> Self {
    self.input_stays_open = true;
    self
  }

  /// First for the program to end by itself, and then once more for what it started.
  pub fn linger(mut self, linger: Duration) -> Self {
    self.linger = linger;
    self
  }

  /// In bytes, for the program and for each one that it starts. Beyond it, asking for memory fails.
  pub fn memory_of_each(mut self, most: usize) -> Self {
    self.memory_of_each = Some(most);
    self
  }

  /// Has to be called inside tokio.
  pub fn start(mut self) -> Result<Running, ProcessError> {
    let name = self.name();
    // npm's `codex.cmd` runs plain `node`, which `cmd.exe` would look for in the project's folder first.
    self
      .environment
      .insert(0, ("NoDefaultCurrentDirectoryInExePath", "1".into()));
    let mut command = self.command();
    command
      .stdin(Stdio::piped())
      .stdout(Stdio::piped())
      .stderr(Stdio::piped());
    let mut child = spawn(command, &name, self.memory_of_each)?;

    let mut stdin = child.stdin().take().expect("stdin was piped above");
    let stdout = child.stdout().take().expect("stdout was piped above");
    let stderr = child.stderr().take().expect("stderr was piped above");
    let input = self.input;
    let (more, mut writes) = mpsc::unbounded_channel::<Write>();
    Ok(Running {
      name,
      child,
      stdout: BufReader::new(stdout),
      line: Vec::new(),
      stage: Stage::Running,
      linger: self.linger,
      errors: AbortOnDropHandle::new(tokio::spawn(end_of(stderr))),
      more: self.input_stays_open.then_some(more),
      _input: AbortOnDropHandle::new(tokio::spawn(async move {
        // A program that ends without reading everything breaks the pipe. Its exit code says more than this error.
        let _ = stdin.write_all(input.as_bytes()).await;
        let _ = stdin.flush().await;
        while let Some(Write { text, written }) = writes.recv().await {
          if stdin.write_all(text.as_bytes()).await.is_ok() && stdin.flush().await.is_ok() {
            let _ = written.send(());
          }
        }
        let _ = stdin.shutdown().await;
      })),
    })
  }

  /// The output ends only when nothing is left that could write to it. [`Launch::input`], [`Launch::keep_input_open`]
  /// and [`Launch::linger`] do nothing here. Has to be called inside tokio.
  pub fn start_watched(self, typing: bool) -> Result<(Watched, PipeReader), ProcessError> {
    let name = self.name();
    let failed = |source| ProcessError::Start {
      program: name.clone(),
      source,
    };
    let (output, stdout) = io::pipe().map_err(failed)?;
    let stderr = stdout.try_clone().map_err(failed)?;
    let mut command = self.command();
    command
      // Not an empty pipe: `rg` for one would search that instead of the folder.
      .stdin(if typing { Stdio::piped() } else { Stdio::null() })
      .stdout(stdout)
      .stderr(stderr);
    // Our own ends for writing are gone after this. Otherwise the output would never end.
    let mut child = spawn(command, &name, self.memory_of_each)?;
    let input = child.stdin().take();
    Ok((Watched { name, child, input }, output))
  }

  fn name(&self) -> String {
    self
      .program
      .file_stem()
      .unwrap_or_default()
      .to_string_lossy()
      .into_owned()
  }

  fn command(&self) -> Command {
    let mut command = Command::new(&self.program);
    command.args(&self.arguments).current_dir(&self.folder);
    for (variable, _) in std::env::vars_os() {
      // Windows does not tell `Path` and `PATH` apart.
      let upper = variable.to_string_lossy().to_uppercase();
      if self.hidden.iter().any(|beginning| upper.starts_with(beginning)) {
        command.env_remove(variable);
      }
    }
    command.envs(self.environment.iter().map(|(name, value)| (name, value)));
    command
  }
}

pub(crate) fn too_deep(folder: &Path, error: &io::Error) -> Option<ProcessError> {
  let length = folder.as_os_str().encode_wide().count();
  let is_it = error.raw_os_error() == Some(ERROR_DIRECTORY as i32) && length > LONGEST_FOLDER;
  is_it.then_some(ProcessError::FolderTooDeep { length })
}

/// The job ends the whole tree when its last handle closes, so also when we crash.
fn spawn(command: Command, name: &str, memory_of_each: Option<usize>) -> Result<Box<dyn ChildWrapper>, ProcessError> {
  let folder = command.as_std().get_current_dir().map(Path::to_owned);
  let mut command = CommandWrap::from(command);
  command.wrap(CreationFlags(CREATE_NO_WINDOW)).wrap(KillOnDrop);
  if let Some(most) = memory_of_each {
    // Before the job below, which lets the program run.
    command.wrap(MemoryOfEach(most));
  }
  command.wrap(JobObject).spawn().map_err(|source| {
    let too_deep = folder.and_then(|folder| too_deep(&folder, &source));
    too_deep.unwrap_or_else(|| ProcessError::Start {
      program: name.into(),
      source,
    })
  })
}

pub(crate) enum Limit {
  /// A child stands still until it is in a job of its own. If we were killed in between, it would do so for ever, and
  /// keep its program file and what it inherited open.
  ChildrenEndWithUs,
  /// In bytes. Beyond it, asking for memory fails, and that ends this program.
  Memory(usize),
}

pub(crate) fn limit_this_program(by: Limit) -> io::Result<()> {
  // SAFETY: it only gives the number that stands for this program, which is no handle that could be closed.
  limit(unsafe { GetCurrentProcess() }, by).map(drop)
}

#[derive(Debug)]
struct MemoryOfEach(usize);

impl CommandWrapper for MemoryOfEach {
  fn wrap_child(&mut self, child: Box<dyn ChildWrapper>, _: &CommandWrap) -> io::Result<Box<dyn ChildWrapper>> {
    let process = child.process_handle().ok_or(io::ErrorKind::Unsupported)?;
    let job = limit(process.as_raw_handle(), Limit::Memory(self.0))?;
    // SAFETY: the job is ours and is not used after this. Its limit holds until the last program in it has ended.
    unsafe { CloseHandle(job) };
    Ok(child)
  }
}

fn limit(process: HANDLE, by: Limit) -> io::Result<HANDLE> {
  let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
  match by {
    Limit::ChildrenEndWithUs => limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    Limit::Memory(most) => {
      limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY;
      limits.ProcessMemoryLimit = most;
    }
  }
  // SAFETY: `limits` lives until the call is over and has the size that is given, and `process` stays open meanwhile. If
  // nobody closes the job, it holds as long as we run, and Windows closes it when we end.
  let (job, done) = unsafe {
    let job = CreateJobObjectW(ptr::null(), ptr::null());
    let done = SetInformationJobObject(
      job,
      JobObjectExtendedLimitInformation,
      ptr::from_ref(&limits).cast(),
      size_of_val(&limits) as u32,
    ) != 0
      && AssignProcessToJobObject(job, process) != 0;
    (job, done)
  };
  match done {
    true => Ok(job),
    false => Err(io::Error::last_os_error()),
  }
}

/// By itself Windows keeps a program that has crashed until it has written a report with what was in the memory. That can
/// take most of a minute, and whoever waits for the end of the program waits too.
pub fn leave_no_crash_report() {
  const SEM_NOGPFAULTERRORBOX: u32 = 2;
  add_to_the_error_mode(SEM_NOGPFAULTERRORBOX);
}

/// If the file of a program is none, or a library of it is missing, Windows shows a box in its own name, and the start waits
/// until somebody has closed it. With this it fails at once. What this program starts from now on inherits it.
pub fn show_no_box() {
  const SEM_FAILCRITICALERRORS: u32 = 1;
  add_to_the_error_mode(SEM_FAILCRITICALERRORS);
}

/// For one that cannot be ended and whose work nobody wants any more.
pub(crate) fn let_others_go_first(thread: &JoinHandle<()>) {
  // SAFETY: the handle is open for as long as `thread` is there.
  if unsafe { SetThreadPriority(thread.as_raw_handle(), THREAD_PRIORITY_IDLE) } == 0 {
    tracing::warn!(error = %io::Error::last_os_error(), "a thread that nobody waits for keeps its place");
  }
}

fn add_to_the_error_mode(flag: u32) {
  // In windows-sys they are behind a feature that nothing else here needs.
  #[link(name = "kernel32")]
  unsafe extern "system" {
    safe fn GetErrorMode() -> u32;
    safe fn SetErrorMode(mode: u32) -> u32;
  }
  SetErrorMode(GetErrorMode() | flag);
}

/// Dropping it ends the program and everything it started.
pub struct Watched {
  name: String,
  child: Box<dyn ChildWrapper>,
  pub input: Option<ChildStdin>,
}

impl Watched {
  pub async fn ended(&mut self) -> io::Result<ExitStatus> {
    self.child.inner_mut().wait().await
  }

  pub async fn all_ended(&mut self) -> io::Result<()> {
    self.child.wait().await.map(drop)
  }

  pub fn end(&mut self) {
    end(&mut self.child, &self.name);
  }
}

impl Drop for Watched {
  fn drop(&mut self) {
    self.end();
  }
}

fn end(child: &mut Box<dyn ChildWrapper>, name: &str) {
  if let Err(error) = child.start_kill() {
    tracing::warn!(program = name, %error, "could not end the program");
  }
}

fn reach_directly(set: Option<String>) -> String {
  match set.as_deref().map(str::trim) {
    None | Some("") => "127.0.0.1".into(),
    // In a list the star would mean nothing to most programs.
    Some("*") => "*".into(),
    Some(list) => format!("{list},127.0.0.1"),
  }
}

struct Write {
  text: String,
  written: oneshot::Sender<()>,
}

/// Dropping it ends the program and everything it started.
pub struct Running {
  name: String,
  child: Box<dyn ChildWrapper>,
  stdout: BufReader<ChildStdout>,
  /// It stays here when [`Running::next_line`] is dropped halfway.
  line: Vec<u8>,
  stage: Stage,
  linger: Duration,
  errors: AbortOnDropHandle<String>,
  more: Option<mpsc::UnboundedSender<Write>>,
  _input: AbortOnDropHandle<()>,
}

#[derive(Clone, Copy)]
enum Stage {
  Running,
  Gone {
    until: Instant,
  },
  /// We have ended the rest, but what they had written is still in the pipe.
  Cleared,
  Over,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exit {
  /// `None` if we had to end it.
  pub code: Option<i32>,
  pub errors: String,
}

impl Running {
  /// A last line without an end is a line too. It can be dropped and called again without losing anything.
  pub async fn next_line(&mut self) -> Result<Option<String>, ProcessError> {
    loop {
      let limit = match self.stage {
        Stage::Running => None,
        Stage::Gone { until } => Some(until),
        // From now, however late we come to read. It only runs out if something outside the job holds the pipe open.
        Stage::Cleared => Some(Instant::now() + self.linger),
        Stage::Over => return Ok(None),
      };
      let room = (LONGEST_LINE - self.line.len()) as u64;
      let mut stdout = (&mut self.stdout).take(room);
      tokio::select! {
        biased;
        read = stdout.read_until(b'\n', &mut self.line) => {
          read.map_err(|source| ProcessError::Read { program: self.name.clone(), source })?;
          if !self.line.ends_with(b"\n") {
            if self.line.len() == LONGEST_LINE {
              return Err(ProcessError::LineTooLong { program: self.name.clone() });
            }
            self.stage = Stage::Over;
          }
          return Ok(self.take_line());
        }
        // The inner child is the program alone; the job would wait for everything it started.
        _ = self.child.inner_mut().wait(), if limit.is_none() => {
          self.stage = Stage::Gone { until: Instant::now() + self.linger };
        }
        () = sleep_until(limit.unwrap_or_else(Instant::now)), if limit.is_some() => {
          if let Stage::Cleared = self.stage {
            self.stage = Stage::Over;
            return Ok(self.take_line());
          }
          self.end();
          self.stage = Stage::Cleared;
        }
      }
    }
  }

  fn take_line(&mut self) -> Option<String> {
    let line = std::mem::take(&mut self.line);
    if line.is_empty() {
      return None;
    }
    let line = line.strip_suffix(b"\n").unwrap_or(&line);
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    Some(String::from_utf8_lossy(line).into_owned())
  }

  /// Needs [`Launch::keep_input_open`]. `written` is dropped if the program does not read any more.
  pub fn write(&self, text: String, written: oneshot::Sender<()>) {
    if let Some(more) = &self.more {
      let _ = more.send(Write { text, written });
    }
  }

  /// What was written before still goes in.
  pub fn close_input(&mut self) {
    self.more = None;
  }

  /// Without its own end. Once this is over, nothing of it works any more. Gives what it had written and nobody has read.
  pub async fn cut_off(&mut self) -> Vec<String> {
    self.end();
    let deadline = Instant::now() + LINGER;
    let _ = timeout_at(deadline, self.child.wait()).await;
    let mut unread = Vec::new();
    let read = async {
      while let Ok(Some(line)) = self.next_line().await {
        unread.push(line);
      }
    };
    let _ = timeout_at(deadline, read).await;
    unread
  }

  /// Lines not read are lost.
  pub async fn finish(&mut self) -> Exit {
    let deadline = Instant::now() + self.linger;
    // It could not end while it waits for somebody to read.
    let _ = timeout_at(deadline, async { while let Ok(Some(_)) = self.next_line().await {} }).await;
    let status = timeout_at(deadline, self.child.inner_mut().wait()).await;
    self.end();
    let errors = timeout(LINGER, &mut self.errors).await;
    Exit {
      code: status.ok().and_then(Result::ok).and_then(|status| status.code()),
      errors: errors.ok().and_then(Result::ok).unwrap_or_default(),
    }
  }

  /// Does not wait until it has ended.
  pub fn end(&mut self) {
    end(&mut self.child, &self.name);
  }
}

impl Drop for Running {
  fn drop(&mut self) {
    self.end();
  }
}

/// Reads on although only the end is kept, or the program would wait for us.
async fn end_of(mut pipe: impl AsyncRead + Unpin) -> String {
  let mut kept = Vec::new();
  let mut buffer = [0; 4096];
  while let Ok(read @ 1..) = pipe.read(&mut buffer).await {
    kept.extend_from_slice(&buffer[..read]);
    if kept.len() > 2 * KEPT_ERRORS {
      kept.drain(..kept.len() - KEPT_ERRORS);
    }
  }
  String::from_utf8_lossy(&kept[kept.len().saturating_sub(KEPT_ERRORS)..])
    .trim()
    .to_owned()
}

#[cfg(test)]
mod tests {
  use std::env;
  use std::os::windows::process::CommandExt;

  use windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED;
  use windows_sys::Win32::System::Threading::CREATE_BREAKAWAY_FROM_JOB;

  use super::*;

  const WHO: &str = "WHO_ASKS_TO_LEAVE";

  fn helper() -> (PathBuf, [&'static str; 4]) {
    let test = "process::tests::process_helper_whose_child_asks_to_leave";
    (
      env::current_exe().unwrap(),
      ["--exact", test, "--ignored", "--nocapture"],
    )
  }

  #[tokio::test]
  #[ignore = "started by another test"]
  async fn process_helper_whose_child_asks_to_leave() {
    let Ok(who) = env::var(WHO) else { return };
    if who == "runner" {
      limit_this_program(Limit::ChildrenEndWithUs).unwrap();
    }
    let left = std::process::Command::new("cmd")
      .args(["/c", "exit"])
      .creation_flags(CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB)
      .status();
    println!("\n{who}: {:?}", left.map_err(|error| error.raw_os_error()));
    if who == "runner" {
      let (program, arguments) = helper();
      let agent = Launch::new(program, &env::temp_dir()).args(arguments).env(WHO, "agent");
      let mut agent = agent.start().unwrap();
      while let Some(line) = agent.next_line().await.unwrap() {
        println!("{line}");
      }
    }
  }

  #[test]
  fn process_lets_no_child_out_of_its_job() {
    let (program, arguments) = helper();
    let said = std::process::Command::new(program)
      .args(arguments)
      .env(WHO, "runner")
      .output()
      .unwrap();
    let said = String::from_utf8(said.stdout).unwrap();
    for who in ["runner", "agent"] {
      let refused = format!("{who}: Err(Some({ERROR_ACCESS_DENIED}))");
      assert!(said.lines().any(|line| line == refused), "{who} in {said}");
    }
  }

  #[test]
  #[ignore = "started by another test"]
  fn process_helper_that_takes_memory() {
    let Ok(who) = env::var(WHO) else { return };
    let taken = |megabytes: usize| Vec::<u8>::new().try_reserve_exact(megabytes << 20).is_ok();
    println!("\n{who}: {} {}", taken(8), taken(512));
    if who == "first" {
      let itself = std::process::Command::new(env::current_exe().unwrap())
        .args(env::args().skip(1))
        .env(WHO, "second")
        .output()
        .unwrap();
      println!("{}", String::from_utf8(itself.stdout).unwrap());
    }
  }

  #[tokio::test]
  async fn process_limits_the_memory_of_each_program_alone() {
    let test = "process::tests::process_helper_that_takes_memory";
    let launch = Launch::new(env::current_exe().unwrap(), &env::temp_dir())
      .args(["--exact", test, "--ignored", "--nocapture"])
      .env(WHO, "first")
      .memory_of_each(256 << 20);
    let mut running = launch.start().unwrap();
    let mut said = Vec::new();
    while let Some(line) = running.next_line().await.unwrap() {
      said.push(line);
    }
    for who in ["first", "second"] {
      assert!(said.contains(&format!("{who}: true false")), "{said:?}");
    }
  }

  #[test]
  fn process_reaches_us_past_a_proxy() {
    assert_eq!(reach_directly(None), "127.0.0.1");
    assert_eq!(reach_directly(Some(" ".into())), "127.0.0.1");
    assert_eq!(reach_directly(Some("*".into())), "*");
    assert_eq!(
      reach_directly(Some("localhost,.corp".into())),
      "localhost,.corp,127.0.0.1"
    );
  }
}
