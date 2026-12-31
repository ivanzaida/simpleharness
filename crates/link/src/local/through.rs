use std::path::PathBuf;
use std::time::Duration;

use futures_util::future::BoxFuture;
use tokio::time::{Instant, sleep};

use super::pipe::{Reached, address, reach};
use super::{Local, PAUSE, aside};
use crate::runner::{Runner, RunnerError, Way};
use crate::told;
use crate::told::Told;

/// A program that has only just started opens the doors a moment after its own.
const PATIENCE: Duration = Duration::from_secs(3);

/// The runner of another computer. The program that keeps the connection to the relay lets a window in at a door of its own.
pub struct Through {
  keeper: Local,
  door: PathBuf,
  name: String,
}

impl Through {
  pub fn new(keeper: Local, door: PathBuf, name: String) -> Self {
    Self { keeper, door, name }
  }

  async fn connect(&self) -> Result<Way, Told> {
    // Only so that it runs: who comes in here says nothing.
    drop(self.keeper.connect().await?);
    let door = self.door.clone();
    let address = aside(move || address(&door)).await;
    let address = address.map_err(|error| Told::said(error.to_string()))?;
    let deadline = Instant::now() + PATIENCE;
    while Instant::now() < deadline {
      if let Reached::Runner(pipe) = reach(&address)? {
        let (incoming, outgoing) = tokio::io::split(pipe);
        return Ok(Way {
          incoming: Box::new(incoming),
          outgoing: Box::new(outgoing),
        });
      }
      sleep(PAUSE).await;
    }
    Err(told!("device.not_there"))
  }
}

impl Runner for Through {
  fn name(&self) -> &str {
    &self.name
  }

  fn is_on_this_computer(&self) -> bool {
    false
  }

  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>> {
    Box::pin(async {
      self.connect().await.map_err(|why| RunnerError::NotStarted {
        name: self.name.clone(),
        why,
      })
    })
  }
}
