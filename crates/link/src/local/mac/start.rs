use std::ffi::OsString;
use std::io;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::{Arc, OnceLock};
use std::thread;

/// Dropping this does not end it.
pub struct Started(Arc<OnceLock<u32>>);

impl Started {
  pub fn exit(&self) -> Option<u32> {
    self.0.get().copied()
  }
}

/// In a session of its own, so that neither the end of a terminal nor a signal to the window's group reaches it.
pub fn start(program: &Path, arguments: &[OsString], folder: &Path) -> io::Result<Started> {
  let mut command = Command::new(program);
  command
    .args(arguments)
    .current_dir(folder)
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null());
  // SAFETY: between the fork and the start of the program only what is safe in a signal handler may be called, and this is.
  unsafe {
    command.pre_exec(|| match libc::setsid() {
      -1 => Err(io::Error::last_os_error()),
      _ => Ok(()),
    });
  }
  let mut child = command.spawn()?;
  let code = Arc::new(OnceLock::new());
  let told = code.clone();
  // Until somebody asks how it ended, the system keeps it among the programs.
  thread::Builder::new()
    .name("waits for the runner".into())
    .spawn(move || {
      if let Ok(status) = child.wait() {
        let _ = told.set(code_of(status));
      }
    })?;
  Ok(Started(code))
}

/// As a shell tells of a program that a signal has ended.
fn code_of(status: ExitStatus) -> u32 {
  let code = status.code().or_else(|| Some(128 + status.signal()?));
  code.and_then(|code| u32::try_from(code).ok()).unwrap_or(1)
}
