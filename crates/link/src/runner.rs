use std::path::PathBuf;

use futures_util::future::BoxFuture;
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::io::{AsyncRead, AsyncWrite};

use crate::told;
use crate::told::Told;

pub trait Runner: Send + Sync + 'static {
  fn name(&self) -> &str;

  /// Also starts the runner if it is not running.
  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>>;

  /// Else a path of the runner means nothing here, and one of here nothing to it.
  fn is_on_this_computer(&self) -> bool {
    true
  }

  /// Of [`RunnerError::NoData`]: the person says where they are.
  fn works_in(&self, _: PathBuf) -> BoxFuture<'_, Result<(), Told>> {
    Box::pin(async { Err(told!("storage.not_here")) })
  }
}

pub struct Way {
  pub incoming: Box<dyn AsyncRead + Send + Unpin>,
  pub outgoing: Box<dyn AsyncWrite + Send + Unpin>,
}

#[derive(Debug, thiserror::Error)]
pub enum RunnerError {
  #[error("{}", self.told())]
  NotStarted { name: String, why: Told },
  #[error("{}", self.told())]
  NoData { why: Told },
  #[error("{}", self.told())]
  OtherVersion { name: String, version: String },
  #[error("{}", self.told())]
  NewerVersion { name: String, version: String },
  #[error("{}", self.told())]
  Lost { name: String, why: Told },
  /// The connection goes on after this one, and after `Unanswered`.
  #[error("{}", self.told())]
  NotSent { name: String, why: Told },
  #[error("{}", self.told())]
  Unanswered { name: String, why: Told },
}

impl RunnerError {
  pub fn told(&self) -> Told {
    match self {
      Self::NotStarted { name, why } => told!("runner.not_started", name, why),
      Self::NoData { why } => why.clone(),
      Self::OtherVersion { name, version } => told!("runner.other_version", name, version),
      Self::NewerVersion { name, version } => told!("runner.newer_version", name, version),
      Self::Lost { name, why } => told!("runner.lost", name, why),
      Self::NotSent { name, why } => told!("runner.not_sent", name, why),
      Self::Unanswered { name, why } => told!("runner.unanswered", name, why),
    }
  }
}

pub trait Talk: Send + Sync + 'static {
  /// Numbers with dots between them. Only two of the same version talk, so a message can change with every version.
  const VERSION: &'static str;
  type Ask: Serialize + DeserializeOwned + Send + Sync + 'static;
  type Reply: Serialize + DeserializeOwned + Send + Sync + 'static;
  type News: Serialize + DeserializeOwned + Send + Sync + 'static;
}
