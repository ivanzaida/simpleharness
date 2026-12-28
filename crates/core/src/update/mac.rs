use std::io;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use shipmap_sdk::VerifiedArtifact;
use simpleharness_link::told;

use super::Installer;
use super::record::Ended;

const PAUSE: Duration = Duration::from_millis(100);

/// No installer puts the app there, so all the others are never asked for.
pub fn installer() -> Option<Arc<dyn Installer>> {
  None
}

pub fn shows_no_window(_: &mut Command) {}

pub struct Running(libc::pid_t);

pub fn running(number: u32) -> io::Result<Running> {
  libc::pid_t::try_from(number).map(Running).map_err(io::Error::other)
}

impl Running {
  /// `false` if it still runs after that.
  pub fn ends_within(&self, patience: Duration) -> bool {
    let begun = Instant::now();
    loop {
      // SAFETY: it takes two numbers, and zero sends nothing.
      let is_there = unsafe { libc::kill(self.0, 0) } == 0;
      if !is_there && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) {
        return true;
      }
      if begun.elapsed() > patience {
        return false;
      }
      thread::sleep(PAUSE);
    }
  }
}

pub fn installs(_: &VerifiedArtifact, _: &Path) -> Ended {
  Ended::NotBegun(told!("update.not_installed"))
}

pub fn opens(_: &Path) -> io::Result<()> {
  Err(io::ErrorKind::Unsupported.into())
}
