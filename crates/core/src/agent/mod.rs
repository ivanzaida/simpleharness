//! The agents. What is particular to one of them stays in its module.

use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::Arc;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::event::{End, Event, Step};
use crate::process::ProcessError;
use crate::secret::Secret;

mod chat;
mod claude_code;
mod codex;

pub use chat::ChatApi;
pub use claude_code::ClaudeCode;
pub use codex::Codex;

pub trait Agent: Send + Sync + 'static {
  /// Works on one turn until it is over, and sends its steps on the way.
  ///
  /// Dropping the future stops the turn. Whatever it started, a program or a request, has to end with it.
  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<(), AgentError>>;
}

/// What the person asks for.
#[derive(Clone, Debug)]
pub struct Turn {
  pub prompt: String,
  pub workspace: PathBuf,
  /// As its maker writes it. Without one the agent takes its own default.
  pub model: Option<String>,
}

/// Where Claude Code and Codex find our tools. One run gets one token.
#[derive(Clone, Debug)]
pub struct ToolAccess {
  pub url: String,
  pub token: Secret,
}

impl ToolAccess {
  /// The name our server has in the settings of Claude Code and Codex. Both call its tools `mcp__harness__<tool>`.
  pub const SERVER: &'static str = "harness";
}

/// Another address for the model than its maker's. Tests and `prove --fake` put a scripted model there.
#[derive(Clone, Debug)]
pub struct Endpoint {
  /// Without the path of the API: `http://127.0.0.1:4000`.
  pub url: String,
  pub key: Secret,
}

/// A variant for each thing the window offers something else for.
#[derive(Debug, thiserror::Error)]
pub enum AgentError {
  #[error(transparent)]
  Process(#[from] ProcessError),
  #[error("{agent} is signed out. Sign in with `{command}`")]
  SignedOut { agent: &'static str, command: &'static str },
  #[error("{provider} does not accept the key")]
  KeyRefused { provider: String },
  /// Anything else, as a whole sentence for the person.
  #[error("{0}")]
  Failed(String),
}

/// Takes the steps of a turn.
pub struct Steps(mpsc::Sender<Event>);

impl Steps {
  /// Waits while the receiver is behind.
  pub async fn send(&self, step: Step) {
    // Without a receiver the turn is about to be dropped, so there is nothing to do about it here.
    let _ = self.0.send(Event::Step(step)).await;
  }
}

/// Runs a turn on a task of its own. The last event is its end, whatever happens; dropping the receiver stops it too.
pub fn start(agent: Arc<dyn Agent>, turn: Turn, stop: CancellationToken) -> mpsc::Receiver<Event> {
  let (events, received) = mpsc::channel(64);
  // Nobody has to wait for this task: a panic in the agent is caught and sent like any other failure.
  tokio::spawn(async move {
    // The agent is called, run and dropped in here, so that a panic in any of the three is caught.
    let work = async {
      // `select!` drops the agent's future before it goes on, so the end comes after everything was stopped.
      tokio::select! {
        biased;
        () = stop.cancelled() => Some(End::Stopped),
        () = events.closed() => None,
        done = agent.run(turn, Steps(events.clone())) => Some(done.map_or_else(End::Failed, |()| End::Done)),
      }
    };
    let end = AssertUnwindSafe(work).catch_unwind().await.unwrap_or_else(|_| {
      let fault = "The agent stopped because of a fault in simpleharness.";
      Some(End::Failed(AgentError::Failed(fault.into())))
    });
    if let Some(end) = end {
      let _ = events.send(Event::End(end)).await;
    }
  });
  received
}
