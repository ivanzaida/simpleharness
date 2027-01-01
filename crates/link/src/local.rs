//! The runner's program claims the [`Pipe`] before it touches anything in the folder, and drops it last of all:
//! from then on the next runner can start.

pub mod door;
#[cfg(windows)]
pub(crate) mod person;
#[cfg_attr(target_os = "macos", path = "local/mac/pipe.rs")]
mod pipe;
#[cfg_attr(target_os = "macos", path = "local/mac/start.rs")]
mod start;
mod through;

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use tokio::task::{JoinError, JoinSet};
use tokio::time::{Instant, MissedTickBehavior, interval, sleep, sleep_until};
use tokio_util::sync::CancellationToken;

use crate::data_folder::CHECKS;
use crate::runner::{Runner, RunnerError, Talk, Way};
use crate::serve::{self, Host, Parting, Service, confirm_end};
use crate::told;
use crate::told::Told;
use pipe::{Came, Reached, cut, reach};
pub use pipe::{Pipe, address};
use start::{Started, start};
pub use through::Through;

const PATIENCE: Duration = Duration::from_secs(30);
/// The system does not tell when a pipe appears or goes.
const PAUSE: Duration = Duration::from_millis(20);
/// A program ends without an error when another one was quicker, and that one can have ended too by the time we look.
const STARTS: usize = 3;

#[derive(Debug, thiserror::Error)]
pub enum PipeError {
  /// The program then has to end with code 0: the window takes any other for a fault.
  #[error("another runner already works for {}", folder.display())]
  Taken { folder: PathBuf },
  #[error("no window can reach the runner for {}: {source}", folder.display())]
  Failed { folder: PathBuf, source: io::Error },
}

/// What a runner that was asked with [`CHECKS`] ends with if the data are not of the app.
pub const NOT_OURS: u32 = 3;

#[derive(Clone)]
pub struct Local {
  program: PathBuf,
  arguments: Vec<OsString>,
  folder: PathBuf,
}

impl Local {
  pub const NAME: &str = if cfg!(target_os = "macos") {
    "This Mac"
  } else {
    "This PC"
  };

  /// The program gets the folder as its last argument.
  pub fn new(program: impl Into<PathBuf>, folder: impl Into<PathBuf>) -> Self {
    Self {
      program: program.into(),
      arguments: Vec::new(),
      folder: folder.into(),
    }
  }

  pub fn arg(mut self, argument: impl Into<OsString>) -> Self {
    self.arguments.push(argument.into());
    self
  }

  async fn connect(&self) -> Result<Way, Told> {
    let folder = self.folder.clone();
    let address = aside(move || address(&folder)).await.map_err(|error| {
      let folder = self.folder.display().to_string();
      told!("runner.folder", folder, why = &error)
    })?;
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
        // Either it lets in the next one in a moment, or it ends and we wait for that.
        Reached::Busy => {}
        Reached::Nobody => match started.as_ref().map(Started::exit) {
          Some(None) => {}
          Some(Some(0)) if starts == STARTS => {
            // Windows keeps the place for a window that hangs and holds on to a runner that is gone.
            return Err(told!("runner.ended"));
          }
          Some(Some(code @ 1..)) => return Err(told!("runner.ended_with", code = code.to_string())),
          _ => {
            started = Some(self.start().await?);
            starts += 1;
          }
        },
      }
      sleep(PAUSE).await;
    }
    Err(told!("runner.not_ready", count = PATIENCE.as_secs()))
  }

  async fn start(&self) -> Result<Started, Told> {
    let program = self.program.clone();
    let mut arguments = self.arguments.clone();
    let folder = self.folder.clone();
    let started = aside(move || {
      // The program starts in that folder, where a relative path would mean another place.
      let folder = std::path::absolute(folder)?;
      arguments.push(folder.clone().into());
      start(&program, &arguments, &folder)
    });
    started.await.map_err(|error| {
      let program = self.program.display().to_string();
      told!("runner.program", program, why = &error)
    })
  }
}

impl Local {
  /// Asks a program of its own, which ends at once and changes nothing in the folder.
  pub async fn holds_data(program: &Path, folder: &Path) -> Result<bool, Told> {
    let asked = Self::new(program, folder).arg(CHECKS).start().await?;
    let deadline = Instant::now() + PATIENCE;
    loop {
      match asked.exit() {
        Some(0) => return Ok(true),
        Some(NOT_OURS) => return Ok(false),
        Some(code) => return Err(told!("runner.ended_with", code = code.to_string())),
        None if Instant::now() >= deadline => return Err(told!("runner.not_ready", count = PATIENCE.as_secs())),
        None => sleep(PAUSE).await,
      }
    }
  }
}

impl Runner for Local {
  fn name(&self) -> &str {
    Self::NAME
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

/// Returns when the runner has to end. Nobody gets in from then on, and once the pipe is dropped the next can start.
pub async fn serve<S: Service>(pipe: &mut Pipe, service: Arc<S>) {
  let host = Host::new(service);
  let over = CancellationToken::new();
  let mut windows = JoinSet::new();
  let mut idle_since = None;
  let mut has_said_why = false;
  let mut looks = interval((pipe.linger / 4).max(Duration::from_millis(1)));
  looks.set_missed_tick_behavior(MissedTickBehavior::Delay);
  let mut asking = Vec::new();
  while asking.is_empty() {
    tokio::select! {
      window = pipe.next() => {
        (idle_since, has_said_why) = (None, false);
        windows.spawn(converse(host.clone(), window, over.clone()));
      }
      Some(done) = windows.join_next() => {
        asking.extend(done.unwrap_or_else(fault));
        looks.reset_immediately();
      }
      _ = looks.tick() => {
        if host.hands_over() {
          break;
        }
        if !windows.is_empty() || !host.is_idle() {
          idle_since = None;
        } else if host.ends_with_its_windows() {
          if host.end_if_idle() {
            break;
          }
        } else if idle_since.get_or_insert_with(Instant::now).elapsed() >= pipe.linger {
          match host.stays_for() {
            Some(stays_for) if !has_said_why => {
              tracing::info!(stays_for, "the runner stays without a window");
              has_said_why = true;
            }
            Some(_) => {}
            None if host.end_if_idle() => break,
            None => {}
          }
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

/// Returns once the windows that are there know it, so that the next one starts a new runner.
pub async fn refuse<T: Talk>(pipe: &mut Pipe, why: &Told) {
  let mut windows = JoinSet::new();
  let deadline = Instant::now() + pipe.linger;
  loop {
    tokio::select! {
      window = pipe.next() => {
        let why = why.clone();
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

/// Gives the connection back only if its window waits to hear that the runner ends.
async fn converse<S: Service>(host: Arc<Host<S>>, window: Came, over: CancellationToken) -> Option<Came> {
  let (mut incoming, mut outgoing) = tokio::io::split(window);
  let parting = tokio::select! {
    parting = host.converse(&mut incoming, &mut outgoing) => parting,
    () = over.cancelled() => Parting::Gone,
  };
  let window = incoming.unsplit(outgoing);
  if let Parting::End = parting {
    return Some(window);
  }
  cut(window);
  None
}

fn fault(error: JoinError) -> Option<Came> {
  tracing::error!(%error, "a fault has cut off a window");
  None
}

async fn aside<T: Send + 'static>(work: impl FnOnce() -> io::Result<T> + Send + 'static) -> io::Result<T> {
  tokio::task::spawn_blocking(work).await.map_err(io::Error::other)?
}
