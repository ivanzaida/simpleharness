use std::fs;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::Command;
use std::ptr;
use std::thread;

use simpleharness_link::local::address;

use super::BRIEF;

pub const NO_FILE: &str = "/dev/null";

/// The sockets are not in the folder, and a runner that is killed leaves its own.
pub fn tidy_up(folder: &Path) {
  let Ok(address) = address(&folder.join("data")) else {
    return;
  };
  for place in 0..32 {
    for end in ["", ".lock"] {
      let _ = fs::remove_file(format!("{address}.{place}{end}"));
    }
  }
}

pub fn quiet(command: &mut Command) -> &mut Command {
  command
}

pub async fn who_answers(data: &Path) -> Option<u32> {
  let socket = match UnixStream::connect(address(data).unwrap() + ".0") {
    Ok(socket) => socket,
    // It was about to end when it answered. The window notices that, and comes again.
    Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused) => return None,
    Err(error) => panic!("the runner has only just answered: {error}"),
  };
  let (mut number, mut size) = (0_i32, size_of::<i32>() as u32);
  let into = (&raw mut number).cast();
  let asked = unsafe {
    libc::getsockopt(
      socket.as_raw_fd(),
      libc::SOL_LOCAL,
      libc::LOCAL_PEERPID,
      into,
      &mut size,
    )
  };
  (asked == 0).then_some(number.cast_unsigned())
}

/// A runner has a session of its own, and all that it starts stays in that.
pub struct Running {
  pub number: u32,
}

impl Running {
  pub fn of(number: u32) -> Self {
    let running = Self { number };
    assert_eq!(unsafe { libc::getsid(running.runner()) }, running.runner());
    running
  }

  fn runner(&self) -> i32 {
    self.number.cast_signed()
  }

  pub fn kill(&self) {
    unsafe { libc::kill(self.runner(), libc::SIGKILL) };
    while unsafe { libc::kill(self.runner(), 0) } == 0 {
      thread::sleep(BRIEF);
    }
  }

  pub fn end(&self) {
    while self.is_at_work() {
      for process in self.session() {
        unsafe { libc::kill(process, libc::SIGKILL) };
      }
      thread::sleep(BRIEF);
    }
  }

  pub fn is_at_work(&self) -> bool {
    !self.session().is_empty()
  }

  fn session(&self) -> Vec<i32> {
    const MORE: usize = 64;
    let count = unsafe { libc::proc_listallpids(ptr::null_mut(), 0) };
    let mut all = vec![0_i32; usize::try_from(count).unwrap() + MORE];
    let count = unsafe { libc::proc_listallpids(all.as_mut_ptr().cast(), size_of_val(&*all) as i32) };
    all.truncate(usize::try_from(count).unwrap());
    all.retain(|process| *process > 0 && unsafe { libc::getsid(*process) } == self.runner());
    all
  }
}
