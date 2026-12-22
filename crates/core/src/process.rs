//! Programs we start: found first, without a console window, and ended together with everything they started.

use std::ffi::{OsStr, OsString};
use std::io::{self, PipeReader};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use process_wrap::tokio::{ChildWrapper, CommandWrap, CreationFlags, JobObject, KillOnDrop};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, ChildStdout, Command};
use tokio::time::{Instant, sleep_until, timeout, timeout_at};
use tokio_util::task::AbortOnDropHandle;
use windows_sys::Win32::Foundation::ERROR_DIRECTORY;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// How long the path of a folder can be in which Windows starts a program, in units of UTF-16. Measured on Windows 11.
const LONGEST_FOLDER: usize = 258;
/// More than any line we ask for. A program that never ends its line would otherwise fill the memory.
const LONGEST_LINE: usize = 32 * 1024 * 1024;
/// How much of the end of stderr is kept.
const KEPT_ERRORS: usize = 8 * 1024;
/// How long a program may take to end once it has said everything, and what it started once the program is gone.
const LINGER: Duration = Duration::from_secs(5);

#[derive(Debug, thiserror::Error)]
pub enum ProcessError {
  #[error("{program} is not installed, or not in the PATH")]
  NotFound { program: String },
  #[error("{program} did not start: {source}")]
  Start { program: String, source: io::Error },
  /// Windows itself only says that the name of the folder is invalid.
  #[error(
    "Windows starts no program in a folder whose path has more than {longest} characters, and this one has {length}. \
     Take a folder further up",
    longest = LONGEST_FOLDER
  )]
  FolderTooDeep { length: usize },
  #[error("reading from {program} failed: {source}")]
  Read { program: String, source: io::Error },
  #[error("{program} wrote a line that is too long")]
  LineTooLong { program: String },
}

/// Finds a program in the PATH: `codex.exe`, or the `codex.cmd` that npm installs.
pub fn find(program: &str) -> Result<PathBuf, ProcessError> {
  find_in(program, &std::env::var_os("PATH").unwrap_or_default())
}

/// The same in a PATH of your own.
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

/// A program about to be started. It has no `Debug`: its environment holds keys.
pub struct Launch {
  program: PathBuf,
  folder: PathBuf,
  arguments: Vec<OsString>,
  hidden: Vec<&'static str>,
  environment: Vec<(&'static str, OsString)>,
  input: String,
  input_stays_open: bool,
  linger: Duration,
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

  /// Keeps our own variables that begin like this from the program. Those set with [`Launch::env`] stay.
  pub fn hide_env(mut self, beginning: &'static str) -> Self {
    self.hidden.push(beginning);
    self
  }

  pub fn env(mut self, name: &'static str, value: impl Into<OsString>) -> Self {
    self.environment.push((name, value.into()));
    self
  }

  /// For a program that talks to a server of ours. Where a proxy is set, it would get those requests, token and all.
  pub fn reach_us_directly(self) -> Self {
    let direct = reach_directly(std::env::var("NO_PROXY").ok());
    self.env("NO_PROXY", direct)
  }

  /// What the program reads from stdin, which is closed after it. Without this it is closed at once.
  pub fn input(mut self, input: impl Into<String>) -> Self {
    self.input = input.into();
    self
  }

  /// For a program that ends as soon as nobody can write to it any more. This one has to be ended.
  pub fn keep_input_open(mut self) -> Self {
    self.input_stays_open = true;
    self
  }

  /// How long the program may take to end by itself, and then what it started. Five seconds unless set.
  pub fn linger(mut self, linger: Duration) -> Self {
    self.linger = linger;
    self
  }

  /// Starts it. Has to be called inside tokio.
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
    let mut child = spawn(command, &name)?;

    let mut stdin = child.stdin().take().expect("stdin was piped above");
    let stdout = child.stdout().take().expect("stdout was piped above");
    let stderr = child.stderr().take().expect("stderr was piped above");
    let (input, stays_open) = (self.input, self.input_stays_open);
    Ok(Running {
      name,
      child,
      stdout: BufReader::new(stdout),
      line: Vec::new(),
      stage: Stage::Running,
      linger: self.linger,
      errors: AbortOnDropHandle::new(tokio::spawn(end_of(stderr))),
      _input: AbortOnDropHandle::new(tokio::spawn(async move {
        // A program that ends without reading everything breaks the pipe. Its exit code says more than this error.
        let _ = stdin.write_all(input.as_bytes()).await;
        let _ = stdin.flush().await;
        if stays_open {
          // Until this task is dropped, together with the program.
          std::future::pending::<()>().await;
        }
        let _ = stdin.shutdown().await;
      })),
    })
  }

  /// Starts it for somebody to look at: stdout and stderr come out of the one pipe, in the order they were written, and it
  /// ends when nothing is left that could write to it. With `typing` stdin stays open; without it the program finds the
  /// end there at once. [`Launch::input`], [`Launch::keep_input_open`] and [`Launch::linger`] do nothing here. Has to be called
  /// inside tokio.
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
    let mut child = spawn(command, &name)?;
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

  /// All but its three streams.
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

/// Whether a program did not start because its folder is too deep.
pub(crate) fn too_deep(folder: &Path, error: &io::Error) -> Option<ProcessError> {
  let length = folder.as_os_str().encode_wide().count();
  let is_it = error.raw_os_error() == Some(ERROR_DIRECTORY as i32) && length > LONGEST_FOLDER;
  is_it.then_some(ProcessError::FolderTooDeep { length })
}

/// Without a window, and in a job that ends the whole tree when its last handle closes, so also when we crash.
fn spawn(command: Command, name: &str) -> Result<Box<dyn ChildWrapper>, ProcessError> {
  let folder = command.as_std().get_current_dir().map(Path::to_owned);
  CommandWrap::from(command)
    .wrap(CreationFlags(CREATE_NO_WINDOW))
    .wrap(KillOnDrop)
    .wrap(JobObject)
    .spawn()
    .map_err(|source| {
      let too_deep = folder.and_then(|folder| too_deep(&folder, &source));
      too_deep.unwrap_or_else(|| ProcessError::Start {
        program: name.into(),
        source,
      })
    })
}

/// A running program that somebody looks at. Dropping it ends the program and everything it started.
pub struct Watched {
  name: String,
  child: Box<dyn ChildWrapper>,
  /// To type into, if it was started for that.
  pub input: Option<ChildStdin>,
}

impl Watched {
  /// Waits for the program itself.
  pub async fn ended(&mut self) -> io::Result<ExitStatus> {
    self.child.inner_mut().wait().await
  }

  /// Waits for the program and everything it started.
  pub async fn all_ended(&mut self) -> io::Result<()> {
    self.child.wait().await.map(drop)
  }

  /// Ends the program and everything it started, without waiting for that.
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

/// The person's own `NO_PROXY` with this computer added.
fn reach_directly(set: Option<String>) -> String {
  match set.as_deref().map(str::trim) {
    None | Some("") => "127.0.0.1".into(),
    // Everything already goes direct. In a list the star would mean nothing to most programs.
    Some("*") => "*".into(),
    Some(list) => format!("{list},127.0.0.1"),
  }
}

/// A running program. Dropping it ends the program and everything it started.
pub struct Running {
  name: String,
  child: Box<dyn ChildWrapper>,
  stdout: BufReader<ChildStdout>,
  /// What has been read of the next line. It stays here when [`Running::next_line`] is dropped halfway.
  line: Vec<u8>,
  stage: Stage,
  linger: Duration,
  errors: AbortOnDropHandle<String>,
  _input: AbortOnDropHandle<()>,
}

/// How far a program is on its way out.
#[derive(Clone, Copy)]
enum Stage {
  Running,
  /// The program itself is gone. What it started may still write, until then.
  Gone {
    until: Instant,
  },
  /// We have ended the rest. What they had written is still in the pipe.
  Cleared,
  /// Everything was read.
  Over,
}

/// How a program ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exit {
  /// `None` if we had to end it.
  pub code: Option<i32>,
  /// The end of what it wrote to stderr. It is for a person to read; nothing in it is ours to rely on.
  pub errors: String,
}

impl Running {
  /// The next line of stdout without its end, `None` after the last. A last line without an end is a line too.
  ///
  /// It can be dropped and called again without losing anything.
  pub async fn next_line(&mut self) -> Result<Option<String>, ProcessError> {
    loop {
      let limit = match self.stage {
        Stage::Running => None,
        Stage::Gone { until } => Some(until),
        // Counted from now: however late we come to read, what is in the pipe is not lost. It only runs out if
        // something outside the job holds the pipe open.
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

  /// What was read, without the line's end; `None` if that is nothing at all.
  fn take_line(&mut self) -> Option<String> {
    let line = std::mem::take(&mut self.line);
    if line.is_empty() {
      return None;
    }
    let line = line.strip_suffix(b"\n").unwrap_or(&line);
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    Some(String::from_utf8_lossy(line).into_owned())
  }

  /// Gives the program a moment to end by itself, ends it otherwise, and says how it went. Lines not read are lost.
  pub async fn finish(mut self) -> Exit {
    let deadline = Instant::now() + self.linger;
    // It could not end while it waits for somebody to read.
    let _ = timeout_at(deadline, async { while let Ok(Some(_)) = self.next_line().await {} }).await;
    let status = timeout_at(deadline, self.child.inner_mut().wait()).await;
    self.end();
    // With the whole tree gone nothing holds the pipe, so this is only a moment.
    let errors = timeout(LINGER, &mut self.errors).await;
    Exit {
      code: status.ok().and_then(Result::ok).and_then(|status| status.code()),
      errors: errors.ok().and_then(Result::ok).unwrap_or_default(),
    }
  }

  fn end(&mut self) {
    end(&mut self.child, &self.name);
  }
}

impl Drop for Running {
  fn drop(&mut self) {
    self.end();
  }
}

/// Reads to the end, so that the program never waits for us, and keeps the last part.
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
  use super::reach_directly;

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
