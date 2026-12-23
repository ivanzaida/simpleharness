use std::io;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use tokio::sync::mpsc;
use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::event::{End, Event, Step};
use crate::process::ProcessError;
use crate::secret::Secret;
use crate::server::ToolServer;
use crate::tools::{Image, Toolbox};

pub(crate) mod chat;
mod claude_code;
mod codex;
mod turns;

pub use chat::ChatApi;
pub use claude_code::ClaudeCode;
pub use codex::Codex;
pub use simpleharness_link::agent::{Model, Standing};
pub(crate) use turns::Turns;

pub trait Agent: Send + Sync + 'static {
  /// Dropping the future stops the turn. Whatever it started, a program or a request, has to end with it.
  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<Ran, AgentError>>;

  /// It asks no model and costs nothing.
  fn standing(&self) -> BoxFuture<'_, Result<Standing, AgentError>> {
    Box::pin(async { Ok(Standing::default()) })
  }

  /// Whether [`Agent::standing`] fails if the balance is used up. Only then a good one means that some is left.
  fn standing_knows_the_balance(&self) -> bool {
    false
  }

  /// The default comes first. Empty if they cannot be found out.
  fn models(&self) -> BoxFuture<'_, Result<Vec<Model>, AgentError>> {
    Box::pin(async { Ok(Vec::new()) })
  }

  /// Dropping the future cancels it.
  fn sign_in(&self) -> BoxFuture<'_, Result<(), AgentError>> {
    Box::pin(async { Err(AgentError::Failed("This account has a key and no sign-in.".into())) })
  }

  /// Not needed where the model calls our own names rightly, as that of Codex does.
  fn tool_name(&self, tool: &str) -> String {
    tool.into()
  }
}

#[derive(Clone)]
pub struct Turn {
  pub prompt: String,
  pub images: Vec<Image>,
  /// Not part of the conversation, and given anew with each turn.
  pub instructions: String,
  pub workspace: PathBuf,
  pub tools: Arc<dyn Toolbox>,
  pub model: Option<String>,
  pub effort: Option<String>,
  pub session: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ran {
  /// In the word that [`UsedUpModel`] has for it. `None` if this one cannot be used up while others still work.
  pub model: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ToolAccess {
  pub url: String,
  pub token: Secret,
}

impl ToolAccess {
  pub const SERVER: &'static str = "harness";
  pub const IN_FRONT: &'static str = "mcp__harness__";
}

#[derive(Clone)]
pub struct Browser(Arc<Show>);

type Show = dyn Fn(&str) -> io::Result<()> + Send + Sync;

impl Browser {
  /// `show` may block. If no browser opens it has to fail at once, for nobody could ever finish the sign-in.
  pub fn new(show: impl Fn(&str) -> io::Result<()> + Send + Sync + 'static) -> Self {
    Self(Arc::new(show))
  }

  pub fn of_this_computer() -> Self {
    Self::new(open_here)
  }

  /// Windows would open anything it is given, a program as well. `http://localhost` is refused too, for the browser may
  /// be on another computer than we are.
  pub async fn show(&self, page: String) -> io::Result<()> {
    if !page.starts_with("https://") {
      return Err(io::Error::other("only addresses that begin with `https://` are opened"));
    }
    self.open(page).await
  }

  /// A server on this computer may have its sign-in over plain HTTP. The caller has to make sure that it is one.
  pub(crate) async fn show_for_server(&self, page: &Url) -> io::Result<()> {
    if !matches!(page.scheme(), "https" | "http") {
      return Err(io::Error::other("only pages on the web are opened"));
    }
    self.open(page.to_string()).await
  }

  async fn open(&self, page: String) -> io::Result<()> {
    let show = self.0.clone();
    let shown = spawn_blocking(move || show(&page)).await;
    // Without what it said when it broke, for that can have the address in it.
    shown.unwrap_or_else(|_| Err(io::Error::other("simpleharness has a fault there")))
  }
}

fn open_here(address: &str) -> io::Result<()> {
  use std::ptr::{null, null_mut};
  use windows_sys::Win32::UI::Shell::ShellExecuteW;
  use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

  let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<_>>();
  let (verb, address) = (wide("open"), wide(address));
  // SAFETY: both texts end with a zero and live until the call is over. The others may be null.
  let done = unsafe {
    ShellExecuteW(
      null_mut(),
      verb.as_ptr(),
      address.as_ptr(),
      null(),
      null(),
      SW_SHOWNORMAL,
    )
  };
  // More than 32 means that it went well, and anything else names an error.
  match done as usize {
    33.. => Ok(()),
    _ => Err(io::Error::last_os_error()),
  }
}

#[derive(Clone, Debug)]
pub struct Endpoint {
  /// Without the path of the API: `http://127.0.0.1:4000`.
  pub url: String,
  pub key: Secret,
}

#[derive(Debug, thiserror::Error)]
pub enum AgentError {
  #[error(transparent)]
  Process(#[from] ProcessError),
  #[error("{agent} is signed out. Sign in with `{command}`")]
  SignedOut { agent: &'static str, command: &'static str },
  #[error("{provider} does not accept the key")]
  KeyRefused { provider: String },
  #[error("{} is at its limit", with_model(agent, model.as_ref()))]
  AtLimit {
    agent: String,
    model: Option<UsedUpModel>,
    until: Option<SystemTime>,
  },
  #[error("This account of {agent} has no money left. Add some, or go on with another one")]
  OutOfMoney { agent: String },
  #[error("{agent} no longer has this conversation")]
  SessionLost { agent: String },
  /// A whole sentence for the person.
  #[error("{0}")]
  Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsedUpModel {
  /// As the agent says it, such as `Opus`. That is not always what a turn takes.
  pub name: String,
  /// What [`Ran::model`] says after a turn with it, where that can be something else than the name.
  pub ran_as: Option<String>,
}

fn with_model(agent: &str, model: Option<&UsedUpModel>) -> String {
  model.map_or_else(|| agent.into(), |model| format!("{agent} ({})", model.name))
}

pub struct Steps(mpsc::Sender<Event>);

impl Steps {
  pub async fn send(&self, step: Step) {
    let _ = self.0.send(Event::Step(step)).await;
  }
}

/// The last event is the end, whatever happens. Dropping the receiver stops the turn too.
pub fn start(agent: Arc<dyn Agent>, turn: Turn, stop: CancellationToken) -> mpsc::Receiver<Event> {
  let (events, received) = mpsc::channel(64);
  tokio::spawn(async move {
    // The agent is called, run and dropped in here, so that a panic in any of the three is caught.
    let work = async {
      // `select!` drops the agent's future before it goes on, so the end comes after everything was stopped.
      tokio::select! {
        biased;
        () = stop.cancelled() => Some(End::Stopped),
        () = events.closed() => None,
        done = agent.run(turn, Steps(events.clone())) => Some(done.map_or_else(End::Failed, |_| End::Done)),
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

/// The server ends when what is given back is dropped.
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
