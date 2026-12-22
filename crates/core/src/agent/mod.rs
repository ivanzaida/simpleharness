//! The agents. What is particular to one of them stays in its module.

use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::event::{End, Event, Step};
use crate::process::ProcessError;
use crate::secret::Secret;
use crate::server::ToolServer;
use crate::tools::Toolbox;

mod chat;
mod claude_code;
mod codex;

pub use chat::ChatApi;
pub use claude_code::ClaudeCode;
pub use codex::Codex;

/// One account of Claude Code, Codex or an API.
pub trait Agent: Send + Sync + 'static {
  /// Works on one turn until it is over, and sends its steps on the way.
  ///
  /// Dropping the future stops the turn. Whatever it started, a program or a request, has to end with it.
  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<(), AgentError>>;

  /// Whether this account can be used now. It asks no model and costs nothing.
  fn standing(&self) -> BoxFuture<'_, Result<Standing, AgentError>> {
    Box::pin(async { Ok(Standing::default()) })
  }

  /// The models of this account, the default first. Empty if it cannot be found out; a name can still be typed.
  fn models(&self) -> BoxFuture<'_, Result<Vec<Model>, AgentError>> {
    Box::pin(async { Ok(Vec::new()) })
  }

  /// Signs in through the agent's own program, which opens the browser, and waits until that is over. Dropping the
  /// future cancels it. We never see the password.
  fn sign_in(&self) -> BoxFuture<'_, Result<(), AgentError>> {
    Box::pin(async { Err(AgentError::Failed("This account has a key and no sign-in.".into())) })
  }
}

/// How an account that can be used is known.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Standing {
  /// Who is signed in, for the person to tell their accounts apart.
  pub name: Option<String>,
  /// The plan it is on, as its maker calls it.
  pub plan: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
  /// What [`Turn::model`] takes.
  pub id: String,
  /// For the person.
  pub name: String,
  /// What [`Turn::effort`] takes, from little to much. Empty if there is nothing to choose.
  pub efforts: Vec<String>,
  /// How much fits into its context, in tokens.
  pub context_window: Option<u64>,
}

/// What the person asks for.
#[derive(Clone)]
pub struct Turn {
  pub prompt: String,
  /// The rules for every agent: where it works, with what, and what the project's `AGENTS.md` says. Not part of the
  /// conversation, and given anew with each turn. Empty if there are none.
  pub instructions: String,
  pub workspace: PathBuf,
  /// All that the agent may use.
  pub tools: Arc<dyn Toolbox>,
  /// As its maker writes it. Without one the agent takes its own default.
  pub model: Option<String>,
  /// How long it thinks, in the word of its model's maker.
  pub effort: Option<String>,
  /// The conversation to go on with, as [`Step::Session`] named it. Without one a new conversation begins.
  pub session: Option<String>,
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
  /// The account's plan or balance is used up for now.
  #[error("{agent} is at its limit")]
  AtLimit {
    agent: String,
    /// When it can be used again, if the agent says so.
    until: Option<SystemTime>,
  },
  /// The conversation to go on with is gone. A new one can be begun with what was said before.
  #[error("{agent} no longer has this conversation")]
  SessionLost { agent: String },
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

/// Our tools for the length of a turn, on a server that goes with what is given back. `name` is who will be calling.
async fn served(
  given: &Option<ToolAccess>,
  turn: &Turn,
  name: &str,
) -> Result<(ToolAccess, Option<ToolServer>), AgentError> {
  if let Some(access) = given {
    return Ok((access.clone(), None));
  }
  let server = ToolServer::start(turn.tools.clone(), name).await;
  let server =
    server.map_err(|error| AgentError::Failed(format!("The tools could not be offered to {name}: {error}.")))?;
  Ok((server.access().clone(), Some(server)))
}
