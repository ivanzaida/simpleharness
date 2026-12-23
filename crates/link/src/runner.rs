use futures_util::future::BoxFuture;
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::io::{AsyncRead, AsyncWrite};

pub trait Runner: Send + Sync + 'static {
  fn name(&self) -> &str;

  /// Also starts the runner if it is not running.
  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>>;
}

pub struct Way {
  pub incoming: Box<dyn AsyncRead + Send + Unpin>,
  pub outgoing: Box<dyn AsyncWrite + Send + Unpin>,
}

#[derive(Debug, thiserror::Error)]
pub enum RunnerError {
  #[error("{name} could not be started: {why}")]
  NotStarted { name: String, why: String },
  #[error("{name} runs version {version} and is still working. Try again when it is done")]
  OtherVersion { name: String, version: String },
  #[error("{name} runs version {version}, which is newer than this window. Close simpleharness and start it again")]
  NewerVersion { name: String, version: String },
  #[error("the connection to {name} is lost: {why}")]
  Lost { name: String, why: String },
  /// The connection goes on after this one, and after `Unanswered`.
  #[error("this cannot be sent to {name}: {why}")]
  NotSent { name: String, why: String },
  #[error("{name} has no answer to this: {why}")]
  Unanswered { name: String, why: String },
}

pub trait Talk: Send + Sync + 'static {
  /// Numbers with dots between them. Only two of the same version talk, so a message can change with every version.
  const VERSION: &'static str;
  type Ask: Serialize + DeserializeOwned + Send + Sync + 'static;
  type Reply: Serialize + DeserializeOwned + Send + Sync + 'static;
  type News: Serialize + DeserializeOwned + Send + Sync + 'static;
}
