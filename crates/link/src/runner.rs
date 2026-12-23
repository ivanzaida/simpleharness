//! A runner as the window sees it, wherever it is.

use futures_util::future::BoxFuture;
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::io::{AsyncRead, AsyncWrite};

/// Where the work is done. On this computer it is [`local`](crate::local); one on another would start `ssh` and hand on
/// its input and output. Nothing else differs between them.
pub trait Runner: Send + Sync + 'static {
  /// For the person: `This PC`.
  fn name(&self) -> &str;

  /// Opens a way to the runner, and starts it if it is not running.
  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>>;
}

/// Carries bytes both ways, in order and without loss, until one side closes it. Each side has its own end.
pub struct Way {
  /// What the other side says.
  pub incoming: Box<dyn AsyncRead + Send + Unpin>,
  /// What we say to it.
  pub outgoing: Box<dyn AsyncWrite + Send + Unpin>,
}

#[derive(Debug, thiserror::Error)]
pub enum RunnerError {
  /// The runner's program is missing, or it ended at once.
  #[error("{name} could not be started: {why}")]
  NotStarted { name: String, why: String },
  /// It is of another version, and still works on something.
  #[error("{name} runs version {version} and is still working. Try again when it is done")]
  OtherVersion { name: String, version: String },
  /// A newer window has replaced the runner while this one was open.
  #[error("{name} runs version {version}, which is newer than this window. Close simpleharness and start it again")]
  NewerVersion { name: String, version: String },
  /// It was there and is gone.
  #[error("the connection to {name} is lost: {why}")]
  Lost { name: String, why: String },
  /// This one message cannot be sent, most likely because it is too long. All others can.
  #[error("this cannot be sent to {name}: {why}")]
  NotSent { name: String, why: String },
  /// It could not answer this one. It goes on with all others.
  #[error("{name} has no answer to this: {why}")]
  Unanswered { name: String, why: String },
}

/// The messages of the two sides.
pub trait Talk: Send + Sync + 'static {
  /// Of the program that says them, in numbers: `1.2.0`. Only two of the same version talk to each other, so a message
  /// can change with every version.
  const VERSION: &'static str;
  /// What the window wants.
  type Ask: Serialize + DeserializeOwned + Send + Sync + 'static;
  /// The answer to it.
  type Reply: Serialize + DeserializeOwned + Send + Sync + 'static;
  /// What the runner says by itself.
  type News: Serialize + DeserializeOwned + Send + Sync + 'static;
}
