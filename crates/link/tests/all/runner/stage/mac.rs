use std::os::unix::process::CommandExt;
use std::process::{Child, Command};
use std::thread;
use std::time::{Duration, Instant};

use super::SOON;

/// The group of a window. Dropping it ends all that is in it.
pub struct Around(i32);

pub fn started(mut window: Command, lets_go: bool) -> (Child, Around) {
  assert!(lets_go, "whoever is in a group can always leave it");
  let window = window.process_group(0).spawn().unwrap();
  let group = Around(window.id().cast_signed());
  (window, group)
}

impl Drop for Around {
  fn drop(&mut self) {
    unsafe { libc::killpg(self.0, libc::SIGKILL) };
  }
}

pub struct Process(i32);

impl Process {
  pub fn of(number: u32) -> Option<Self> {
    let process = Self(number.cast_signed());
    process.is_there().then_some(process)
  }

  fn is_there(&self) -> bool {
    unsafe { libc::kill(self.0, 0) == 0 }
  }

  pub fn ends(&self) -> bool {
    let began = Instant::now();
    while self.is_there() {
      if began.elapsed() > SOON {
        return false;
      }
      thread::sleep(Duration::from_millis(5));
    }
    true
  }

  pub fn kill(&self) {
    unsafe { libc::kill(self.0, libc::SIGKILL) };
  }
}

pub fn has_console_window() -> bool {
  false
}
