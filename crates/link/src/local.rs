//! The runner on this computer: started when it is needed, and reached through a named pipe.
//!
//! The runner's program does this, in this order, so that the next one finds everything as this one left it:
//!
//! ```ignore
//! let mut pipe = Pipe::claim(folder).await?; // Before it touches anything in the folder.
//! match Work::open(folder) {
//!   Ok(service) => local::serve(&mut pipe, Arc::new(service)).await,
//!   Err(error) => local::refuse::<Messages>(&mut pipe, &error.to_string()).await,
//! }
//! drop(pipe); // Last of all: the next runner starts now.
//! ```

mod person;
mod pipe;
mod start;

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use tokio::net::windows::named_pipe::NamedPipeServer;
use tokio::task::{JoinError, JoinSet};
use tokio::time::{Instant, MissedTickBehavior, interval, sleep, sleep_until};
use tokio_util::sync::CancellationToken;

use crate::runner::{Runner, RunnerError, Talk, Way};
use crate::serve::{self, Host, Parting, Service, confirm_end};
pub use pipe::{Pipe, PipeError};
use pipe::{Reached, address, reach};
use start::{Started, start};

/// How long a runner may take to come up, or to go when another one is to follow.
const PATIENCE: Duration = Duration::from_secs(30);
/// Windows does not tell when a pipe appears or goes, so we look again this often.
const PAUSE: Duration = Duration::from_millis(20);
/// How often a program is started that ends without an error. It does so when another one was quicker, and that one can
/// have ended too by the time we look.
const STARTS: usize = 3;

/// The runner for one data folder.
pub struct Local {
  program: PathBuf,
  arguments: Vec<OsString>,
  folder: PathBuf,
}

impl Local {
  /// The runner's program, and the folder of its data, which is made if there is none. The program gets the folder as its
  /// last argument.
  pub fn new(program: impl Into<PathBuf>, folder: impl Into<PathBuf>) -> Self {
    Self {
      program: program.into(),
      arguments: Vec::new(),
      folder: folder.into(),
    }
  }

  /// Something else to tell the program, before the folder.
  pub fn arg(mut self, argument: impl Into<OsString>) -> Self {
    self.arguments.push(argument.into());
    self
  }

  async fn connect(&self) -> Result<Way, String> {
    let folder = self.folder.clone();
    let address = aside(move || address(&folder))
      .await
      .map_err(|error| format!("its folder {} cannot be used: {error}", self.folder.display()))?;
    let deadline = Instant::now() + PATIENCE;
    let mut starts = 0;
    let mut started: Option<Started> = None;
    while Instant::now() < deadline {
      match reach(&address)? {
        Reached::Runner(pipe) => {
          let (incoming, outgoing) = tokio::io::split(pipe);
          return Ok(Way {
            incoming: Box::new(incoming),
            outgoing: Box::new(outgoing),
          });
        }
        // It is there and takes nobody. Either it lets in the next one in a moment, or it ends and we wait for that.
        Reached::Busy => {}
        Reached::Nobody => match started.as_ref().map(Started::exit) {
          Some(None) => {}
          Some(Some(0)) if starts == STARTS => {
            // Windows keeps the place for a window that hangs and holds on to a runner that is gone.
            return Err(
              "it ended at once. If another window of simpleharness no longer answers, close that one".into(),
            );
          }
          Some(Some(code @ 1..)) => return Err(format!("it ended at once with code {code}")),
          _ => {
            started = Some(self.start().await?);
            starts += 1;
          }
        },
      }
      sleep(PAUSE).await;
    }
    Err(format!("it was not ready after {} seconds", PATIENCE.as_secs()))
  }

  async fn start(&self) -> Result<Started, String> {
    let program = self.program.clone();
    let mut arguments = self.arguments.clone();
    let folder = self.folder.clone();
    let started = aside(move || {
      // The program starts in that folder, where a relative path would mean another place.
      let folder = std::path::absolute(folder)?;
      arguments.push(folder.clone().into());
      start(&program, &arguments, &folder)
    });
    started
      .await
      .map_err(|error| format!("{}: {error}", self.program.display()))
  }
}

impl Runner for Local {
  fn name(&self) -> &str {
    "This PC"
  }

  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>> {
    Box::pin(async {
      self.connect().await.map_err(|why| RunnerError::NotStarted {
        name: self.name().into(),
        why,
      })
    })
  }
}

/// Serves every window that comes to the pipe. It returns when the runner has to end: no window has been there for a few
/// seconds and nothing works, or a newer window wants to put its own runner here. From then on nobody gets in, and once
/// the pipe is dropped the next runner can start.
pub async fn serve<S: Service>(pipe: &mut Pipe, service: Arc<S>) {
  let host = Host::new(service);
  let over = CancellationToken::new();
  let mut windows = JoinSet::new();
  let mut idle_since = None;
  let mut looks = interval((pipe.linger / 4).max(Duration::from_millis(1)));
  looks.set_missed_tick_behavior(MissedTickBehavior::Delay);
  let mut asking = Vec::new();
  while asking.is_empty() {
    tokio::select! {
      window = pipe.next() => {
        idle_since = None;
        windows.spawn(converse(host.clone(), window, over.clone()));
      }
      Some(done) = windows.join_next() => asking.extend(done.unwrap_or_else(fault)),
      _ = looks.tick() => {
        if !windows.is_empty() || !host.is_idle() {
          idle_since = None;
        } else if idle_since.get_or_insert_with(Instant::now).elapsed() >= pipe.linger && host.end_if_idle() {
          break;
        }
      }
    }
  }
  pipe.close();
  over.cancel();
  while let Some(done) = windows.join_next().await {
    asking.extend(done.unwrap_or_else(fault));
  }
  for window in asking {
    let (mut incoming, mut outgoing) = tokio::io::split(window);
    confirm_end(&mut incoming, &mut outgoing).await;
  }
}

/// Tells every window that comes why the runner cannot work, such as a database that it cannot open, in place of
/// [`serve`]. It returns once those that are there know it. The next window then starts a new runner, which can have more
/// luck.
pub async fn refuse<T: Talk>(pipe: &mut Pipe, why: &str) {
  let mut windows = JoinSet::new();
  let deadline = Instant::now() + pipe.linger;
  loop {
    tokio::select! {
      window = pipe.next() => {
        let why = why.to_owned();
        windows.spawn(async move {
          let (mut incoming, mut outgoing) = tokio::io::split(window);
          serve::refuse::<T>(&mut incoming, &mut outgoing, &why).await;
        });
      }
      Some(_) = windows.join_next() => if windows.is_empty() { break },
      () = sleep_until(deadline), if windows.is_empty() => break,
    }
  }
  pipe.close();
}

/// Gives the connection back if its window has asked the runner to end, and waits to hear that it does.
async fn converse<S: Service>(
  host: Arc<Host<S>>,
  window: NamedPipeServer,
  over: CancellationToken,
) -> Option<NamedPipeServer> {
  let (mut incoming, mut outgoing) = tokio::io::split(window);
  let parting = tokio::select! {
    parting = host.converse(&mut incoming, &mut outgoing) => parting,
    () = over.cancelled() => Parting::Gone,
  };
  let window = incoming.unsplit(outgoing);
  if let Parting::End = parting {
    return Some(window);
  }
  // Closing alone would leave a window connected that does not read: a write that it has not taken holds the pipe open.
  let _ = window.disconnect();
  None
}

fn fault(error: JoinError) -> Option<NamedPipeServer> {
  tracing::error!(%error, "a fault has cut off a window");
  None
}

/// Runs what makes the thread wait on a thread for that.
async fn aside<T: Send + 'static>(work: impl FnOnce() -> io::Result<T> + Send + 'static) -> io::Result<T> {
  tokio::task::spawn_blocking(work).await.map_err(io::Error::other)?
}
