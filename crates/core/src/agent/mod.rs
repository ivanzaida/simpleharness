//! The agents. What is particular to one of them stays in its module.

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

/// One account of Claude Code, Codex or an API.
pub trait Agent: Send + Sync + 'static {
  /// Works on one turn until it is over, and sends its steps on the way.
  ///
  /// Dropping the future stops the turn. Whatever it started, a program or a request, has to end with it.
  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<Ran, AgentError>>;

  /// Whether this account can be used now. It asks no model and costs nothing.
  fn standing(&self) -> BoxFuture<'_, Result<Standing, AgentError>> {
    Box::pin(async { Ok(Standing::default()) })
  }

  /// Whether [`Agent::standing`] would fail with [`AgentError::AtLimit`] if the balance were used up. Only then a good one
  /// means that there is something left.
  fn standing_knows_the_balance(&self) -> bool {
    false
  }

  /// The models of this account, the default first. Empty if it cannot be found out; a name can still be typed.
  fn models(&self) -> BoxFuture<'_, Result<Vec<Model>, AgentError>> {
    Box::pin(async { Ok(Vec::new()) })
  }

  /// Signs in through the agent's own program, in the [`Browser`] that the agent was given, and waits until that is over.
  /// Dropping the future cancels it. We never see the password.
  fn sign_in(&self) -> BoxFuture<'_, Result<(), AgentError>> {
    Box::pin(async { Err(AgentError::Failed("This account has a key and no sign-in.".into())) })
  }

  /// How its model has to call this tool of ours. The instructions of a turn name the tools like this. An agent whose model
  /// calls them rightly by our own names needs nothing here, also if its program puts something in front of them.
  fn tool_name(&self, tool: &str) -> String {
    tool.into()
  }
}

/// What the person asks for.
#[derive(Clone)]
pub struct Turn {
  pub prompt: String,
  /// Pictures the person has added to it.
  pub images: Vec<Image>,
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

/// What there is to know of a turn that went well, beside its steps.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ran {
  /// The model that it really ran with, in the word that [`UsedUpModel`] has for it. A turn can ask for one model by many
  /// names, or by none. `None` if this one cannot be used up while others still work.
  pub model: Option<String>,
}

/// Where Claude Code and Codex find our tools. One run gets one token.
#[derive(Clone, Debug)]
pub struct ToolAccess {
  pub url: String,
  pub token: Secret,
}

impl ToolAccess {
  /// The name our server has in the settings of Claude Code and Codex.
  pub const SERVER: &'static str = "harness";
  /// What both put in front of the names of its tools, `mcp__harness__read_file`. It has the name of the server in it.
  pub const IN_FRONT: &'static str = "mcp__harness__";
}

/// The person's browser, for the page where they sign in to an account or an MCP server. We have no window here, so whoever
/// begins it says how an address gets there.
#[derive(Clone)]
pub struct Browser(Arc<Show>);

type Show = dyn Fn(&str) -> io::Result<()> + Send + Sync;

impl Browser {
  /// `show` is called on a thread where it may block, and only with an address that begins with `https://`, or for an MCP
  /// server on this computer with `http://`. If no browser opens, because no window is there any more for example, it fails
  /// at once, and the sign-in with it: nobody could ever finish it.
  pub fn new(show: impl Fn(&str) -> io::Result<()> + Send + Sync + 'static) -> Self {
    Self(Arc::new(show))
  }

  /// The one that this computer opens a page with. It does not belong to us and stays open when we end.
  pub fn of_this_computer() -> Self {
    Self::new(open_here)
  }

  /// Windows would open anything it is given, a program as well, so it gets nothing but pages. A page on this computer,
  /// `http://localhost`, is refused too: neither Claude Code nor Codex begins a sign-in there, and we may run on another
  /// computer than the window, whose browser would look for it on the wrong one.
  pub async fn show(&self, page: String) -> io::Result<()> {
    if !page.starts_with("https://") {
      return Err(io::Error::other("only addresses that begin with `https://` are opened"));
    }
    self.open(page).await
  }

  /// Shows a page of an MCP server. One that runs on this computer may have its sign-in here as well, over plain HTTP; the
  /// caller has made sure of that. Whether such a page can be shown is for `show` to say.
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
  /// The account has used up what it may for now.
  #[error("{} is at its limit", with_model(agent, model.as_ref()))]
  AtLimit {
    agent: String,
    /// If only one model is used up and the others still work.
    model: Option<UsedUpModel>,
    /// When it can be used again, if the agent says so.
    until: Option<SystemTime>,
  },
  /// A limit too, but not one that is over after a while.
  #[error("This account of {agent} has no money left. Add some, or go on with another one")]
  OutOfMoney { agent: String },
  /// The conversation to go on with is gone. A new one can be begun with what was said before.
  #[error("{agent} no longer has this conversation")]
  SessionLost { agent: String },
  /// Anything else, as a whole sentence for the person.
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
