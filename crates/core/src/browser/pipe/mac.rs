use std::io;
use std::os::fd::OwnedFd;

use tokio::net::unix::pipe::{Receiver, Sender};

use crate::process::{Launch, ProcessError, Running};

pub struct Ours {
  pub to: Sender,
  pub from: Receiver,
}

pub struct Theirs([OwnedFd; 2]);

pub async fn pipes() -> io::Result<(Ours, Theirs)> {
  let (reads, to) = io::pipe()?;
  let (from, writes) = io::pipe()?;
  let ours = Ours {
    to: Sender::from_owned_fd(to.into())?,
    from: Receiver::from_owned_fd(from.into())?,
  };
  Ok((ours, Theirs([reads.into(), writes.into()])))
}

impl Theirs {
  /// Chromium reads from the file with the number 3 and writes to number 4.
  pub fn start(self, launch: Launch) -> io::Result<Result<Running, ProcessError>> {
    let launch = launch.arg("--remote-debugging-pipe").files_from_3(self.0.into())?;
    Ok(launch.start())
  }
}
