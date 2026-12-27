//! An app that Finder or the Dock starts gets a PATH with nothing in it that the person has installed. What they have added is
//! known only to their shell, and often only in the settings that it reads for a terminal.

use std::env;
use std::ffi::{OsString, c_int};
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

/// A window waits for thirty seconds until the runner is there.
const PATIENCE: Duration = Duration::from_secs(10);
/// The settings of a shell can say something of their own before and after.
const MARK: &str = "--simpleharness--";
const MOST: usize = 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum PathError {
  #[error("{shell} cannot be started: {source}")]
  Start { shell: PathBuf, source: io::Error },
  #[error("{shell} has not said its PATH in {} s", .after.as_secs_f32())]
  TooLate { shell: PathBuf, after: Duration },
  #[error("{shell} has ended without its PATH")]
  Nothing { shell: PathBuf },
}

/// # Safety
/// There must be no second thread yet.
pub unsafe fn take_path_of_shell() -> Result<(), PathError> {
  // Every shell sets it, so with it we come from a terminal and have the right PATH already.
  if env::var_os("SHLVL").is_some() {
    return Ok(());
  }
  let shell = env::var_os("SHELL").map(PathBuf::from);
  let shell = shell.filter(|shell| shell.is_absolute());
  let path = path_of(&shell.unwrap_or_else(|| "/bin/zsh".into()), PATIENCE)?;
  // SAFETY: the caller says that there is no other thread.
  unsafe { env::set_var("PATH", path) };
  Ok(())
}

pub fn path_of(shell: &Path, patience: Duration) -> Result<OsString, PathError> {
  let begun = Instant::now();
  // Whole paths, for a name can be an alias. In fish `$PATH` would be a list.
  let ask = format!("/bin/echo {MARK}; /usr/bin/printenv PATH; /bin/echo {MARK}");
  let mut child = Command::new(shell)
    .args(["-l", "-i", "-c", &ask])
    // Otherwise some settings draw a prompt, or go on in another program.
    .env("TERM", "dumb")
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .process_group(0)
    .spawn()
    .map_err(|source| PathError::Start {
      shell: shell.into(),
      source,
    })?;
  let said = child.stdout.take().map(|mut out| listen(&mut out, begun + patience));
  let found = match said {
    Some(Ok(path)) => Ok(path),
    Some(Err(io::ErrorKind::TimedOut)) => {
      if let Ok(group) = c_int::try_from(child.id()) {
        // SAFETY: it takes two numbers and touches no memory of ours. The child is not waited for yet, so the number is its own.
        unsafe { libc::killpg(group, libc::SIGKILL) };
      }
      Err(PathError::TooLate {
        shell: shell.into(),
        after: patience,
      })
    }
    _ => Err(PathError::Nothing { shell: shell.into() }),
  };
  // Alone: what the settings have started beside it is the person's.
  let _ = child.kill();
  let _ = child.wait();
  found
}

/// Not until the end, for something that the settings have started can hold on to the pipe.
fn listen(out: &mut ChildStdout, ends: Instant) -> Result<OsString, io::ErrorKind> {
  let (mut said, mut piece) = (Vec::new(), [0; 4096]);
  loop {
    if let Some(path) = between_the_marks(&said) {
      return Ok(path);
    }
    let left = ends.saturating_duration_since(Instant::now());
    if left.is_zero() || said.len() > MOST {
      return Err(io::ErrorKind::TimedOut);
    }
    let mut wanted = libc::pollfd {
      fd: out.as_raw_fd(),
      events: libc::POLLIN,
      revents: 0,
    };
    let left = c_int::try_from(left.as_millis()).unwrap_or(c_int::MAX).max(1);
    // SAFETY: it is given the one that it is told of.
    match unsafe { libc::poll(&raw mut wanted, 1, left) } {
      0 => {}
      count if count > 0 => match out.read(&mut piece) {
        Ok(0) => return Err(io::ErrorKind::UnexpectedEof),
        Ok(count) => said.extend(&piece[..count]),
        Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
        Err(error) => return Err(error.kind()),
      },
      _ => match io::Error::last_os_error().kind() {
        io::ErrorKind::Interrupted => {}
        kind => return Err(kind),
      },
    }
  }
}

fn between_the_marks(said: &[u8]) -> Option<OsString> {
  let mark = MARK.as_bytes();
  let next = |from: usize| Some(from + said.get(from..)?.windows(mark.len()).position(|part| part == mark)?);
  let begins = next(0)? + mark.len();
  let path = said[begins..next(begins)?].trim_ascii();
  (!path.is_empty()).then(|| OsString::from_vec(path.to_vec()))
}
