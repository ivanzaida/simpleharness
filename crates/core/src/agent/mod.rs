use std::io;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use serde_json::Value;
use simpleharness_link::agent::{Quota, UsedLimit};
use simpleharness_link::install::Program;
use simpleharness_link::settings::AgentKind;
use simpleharness_link::told;
use simpleharness_link::told::Told;
use tokio::sync::mpsc;
use tokio::task::spawn_blocking;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::event::{End, Event, Step, SumsUp};
use crate::hands::Largest;
use crate::process::ProcessError;
use crate::secret::Secret;
use crate::secrets::Covers;
use crate::server::ToolServer;
use crate::tools::{Image, Toolbox};
use search::{Found, Query, SearchError};

pub(crate) mod chat;
mod claude_code;
mod codex;
pub mod search;
mod turns;
mod usage;
pub mod versions;

pub use chat::ChatApi;
pub use claude_code::ClaudeCode;
pub use codex::Codex;
pub use simpleharness_link::agent::{LoginMethod, Model, Standing};
pub(crate) use turns::Turns;

/// `modules/computer-use.md` says under "Pictures" where the sizes are from.
pub const SIGHT_OF_CLAUDE: Largest = Largest {
  side: 1920,
  pixels: 1920 * 1080,
};
pub const SIGHT_OF_OPENAI: Largest = Largest {
  side: 1600,
  pixels: 1600 * 900,
};
pub const SIGHT_OF_DEEPSEEK: Largest = Largest {
  side: 1920,
  pixels: 1300 * 1300,
};

/// Whoever has pressed Stop waits for it.
const LONGEST_LAST_LOOK: Duration = Duration::from_secs(6);

pub(crate) enum ModelDefault {
  Known(&'static str),
  Listed(fn(&[Model]) -> Option<&Model>),
}

impl ModelDefault {
  pub(crate) fn of(kind: Option<&AgentKind>) -> Result<Self, Told> {
    match kind {
      Some(AgentKind::ClaudeCode { .. }) => Ok(Self::Listed(ClaudeCode::default_model)),
      Some(AgentKind::Codex { .. }) | None => Ok(Self::Listed(<[Model]>::first)),
      Some(AgentKind::Api { name, address, .. }) => chat::Maker::at(address.as_str())
        .default_model()
        .map(Self::Known)
        .ok_or_else(|| told!("chat_api.no_default_model", name)),
    }
  }
}

fn picture(media_type: &Value, data: &Value) -> Option<Image> {
  let media_type = media_type.as_str()?;
  let can_be_shown = matches!(media_type, "image/png" | "image/jpeg" | "image/gif" | "image/webp");
  let bytes = BASE64_STANDARD.decode(data.as_str().filter(|_| can_be_shown)?).ok()?;
  Some(Image {
    media_type: media_type.into(),
    bytes: bytes.into(),
  })
}

/// `on_windows` is a variable and a folder in what it names. On a Mac both makers' installers use the same one.
pub(crate) fn place_of(program: Program) -> Result<PathBuf, ProcessError> {
  let (program, on_windows) = match program {
    Program::ClaudeCode => ("claude", ("USERPROFILE", r".local\bin")),
    Program::Codex => ("codex", ("LOCALAPPDATA", r"Programs\OpenAI\Codex\bin")),
  };
  let (root, folder) = if cfg!(windows) {
    on_windows
  } else {
    ("HOME", ".local/bin")
  };
  // An installer can add a folder to PATH only for programs started after it.
  crate::process::find(program).or_else(|missing| {
    let Some(root) = std::env::var_os(root) else {
      return Err(missing);
    };
    let path = PathBuf::from(root).join(folder);
    crate::process::find_in(program, path.as_os_str())
  })
}

pub struct Look {
  /// `None` if it has no program, or none that says it.
  pub version: Option<String>,
  pub standing: Result<Standing, AgentError>,
}

pub trait Agent: Send + Sync + 'static {
  /// Dropping the future stops the turn. Whatever it started, a program or a request, has to end with it.
  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<Ran, AgentError>>;

  /// It asks no model and costs nothing.
  fn standing(&self) -> BoxFuture<'_, Result<Standing, AgentError>> {
    Box::pin(async { Ok(Standing::default()) })
  }

  fn look(&self) -> BoxFuture<'_, Look> {
    Box::pin(async {
      Look {
        version: None,
        standing: self.standing().await,
      }
    })
  }

  /// Whether [`Agent::standing`] fails if the balance is used up. Only then a good one means that some is left.
  fn standing_knows_the_balance(&self) -> bool {
    false
  }

  fn source_of_usage(&self) -> Source {
    Source::Nobody
  }

  /// It asks no model, costs nothing and ends by itself. `None` if the account does not say it at all.
  fn usage(&self) -> BoxFuture<'_, Result<Option<Quota>, AgentError>> {
    Box::pin(async { Ok(None) })
  }

  /// The default comes first. Empty if they cannot be found out.
  fn models(&self) -> BoxFuture<'_, Result<Vec<Model>, AgentError>> {
    Box::pin(async { Ok(Vec::new()) })
  }

  fn sign_in_with(&self, method: Option<LoginMethod>) -> BoxFuture<'_, Result<(), AgentError>> {
    match method {
      None => self.sign_in(),
      Some(_) => Box::pin(async { Err(AgentError::Failed(told!("agent.has_no_sign_in"))) }),
    }
  }

  fn sign_in(&self) -> BoxFuture<'_, Result<(), AgentError>> {
    Box::pin(async { Err(AgentError::Failed(told!("agent.has_no_sign_in"))) })
  }

  /// Dropping the future stops it, like a turn.
  fn search<'a>(&'a self, _: &'a Query) -> BoxFuture<'a, Result<Found, SearchError>> {
    Box::pin(async { Err(AgentError::Failed(told!("agent.cannot_search")).into()) })
  }

  /// Not needed where the model calls our own names rightly, as that of Codex does.
  fn tool_name(&self, tool: &str) -> String {
    tool.into()
  }

  /// The largest picture that this model takes as it is, or its default one. `None` if it sees none.
  fn sight(&self, _model: Option<&str>) -> Option<Largest> {
    None
  }

  /// Whether it asks [`Steps::mail`] after its calls. Of all others, what a person writes meanwhile waits for the end of the
  /// turn, and so does what the app has to say.
  fn takes_messages(&self) -> bool {
    false
  }

  /// If not, the next turn tells it all since the last [`Step::Context`], which then has to come at the beginning of each of
  /// its messages.
  fn keeps_what_was_cut_off(&self) -> bool {
    true
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
  Nobody,
  Server,
  Program,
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
  /// Not in `session` either, though the agent knows all that is in it.
  pub leaves_no_trace: bool,
  pub covers: Option<Arc<Covers>>,
  /// `None` if no picture of an earlier message is among `images`.
  pub in_words: Option<EarlierPicturesInWords>,
  /// `prompt` and `images` once more, for an agent that has to shorten what it is told. In `prompt` an empty line stands
  /// between two of them. Can be empty if there is only the new message.
  pub parts: Vec<Part>,
}

#[derive(Clone, Debug)]
pub struct Part<I = Image> {
  pub text: String,
  pub images: Vec<I>,
  pub is_earlier: bool,
  /// Then no words and no pictures of the person may be in it: they would not count as theirs.
  pub is_from_app: bool,
}

/// Stands in the first of the earlier parts, and has to come before the next one if that is taken away.
pub const CHAT_BEGINS: &str = "<chat>\n";

#[derive(Clone)]
pub struct EarlierPicturesInWords {
  pub prompt: String,
  pub images: Vec<Image>,
}

impl Turn {
  pub fn tell_earlier_pictures_in_words(&mut self) {
    if let Some(EarlierPicturesInWords { prompt, images }) = self.in_words.take() {
      (self.prompt, self.images) = (prompt, images);
    }
  }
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

  pub fn nowhere() -> Self {
    Self::new(|_| Err(io::Error::other(told!("browser.no_window"))))
  }

  /// Windows would open anything it is given, a program as well. `http://localhost` is refused too, for the browser may
  /// be on another computer than we are.
  pub async fn show(&self, page: String) -> io::Result<()> {
    if !page.starts_with("https://") {
      return Err(io::Error::other(told!("browser.not_https")));
    }
    self.open(page).await
  }

  /// A server on this computer may have its sign-in over plain HTTP. The caller has to make sure that it is one.
  pub(crate) async fn show_for_server(&self, page: &Url) -> io::Result<()> {
    if !matches!(page.scheme(), "https" | "http") {
      return Err(io::Error::other(told!("browser.no_page")));
    }
    self.open(page.to_string()).await
  }

  async fn open(&self, page: String) -> io::Result<()> {
    let show = self.0.clone();
    let shown = spawn_blocking(move || show(&page)).await;
    // Without what it said when it broke, for that can have the address in it.
    shown.unwrap_or_else(|_| Err(io::Error::other(told!("browser.fault"))))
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
  #[error("{}", self.told())]
  SignedOut { agent: &'static str, command: &'static str },
  #[error("{}", self.told())]
  KeyRefused { provider: String },
  #[error("{}", self.told())]
  AtLimit {
    agent: String,
    model: Option<UsedUpModel>,
    until: Option<SystemTime>,
  },
  #[error("{}", self.told())]
  OutOfMoney { agent: String },
  #[error("{}", self.told())]
  SessionLost { agent: String },
  #[error("{}", self.told())]
  ModelsUnsaid {
    agent: &'static str,
    documented: Vec<Model>,
  },
  #[error("{0}")]
  Failed(Told),
}

impl AgentError {
  pub fn told(&self) -> Told {
    match self {
      Self::Process(error) => error.told(),
      Self::SignedOut { agent, command } => told!("agent.signed_out", agent = *agent, command = *command),
      Self::KeyRefused { provider } => told!("agent.key_refused", agent = provider),
      Self::AtLimit { agent, model: None, .. } => told!("agent.at_limit", agent),
      Self::AtLimit {
        agent,
        model: Some(model),
        ..
      } => told!("agent.model_at_limit", agent, model = &model.name),
      Self::OutOfMoney { agent } => told!("agent.out_of_money", agent),
      Self::SessionLost { agent } => told!("agent.session_lost", agent),
      Self::ModelsUnsaid { agent, .. } => told!("agent.models_unsaid", agent = *agent),
      Self::Failed(told) => told.clone(),
    }
  }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsedUpModel {
  /// As the agent says it, such as `Opus`. That is not always what a turn takes.
  pub name: String,
  /// As [`Model::id`]. `None` if the one that has met it need not be the one that the turn asked for.
  pub ran_as: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meanwhile {
  pub number: u64,
  pub text: String,
  pub images: Vec<Image>,
  pub is_from_app: bool,
}

pub trait Letters: Send + Sync + 'static {
  fn is_empty(&self) -> bool;

  fn is_steered(&self) -> bool {
    false
  }

  fn give(&self) -> BoxFuture<'_, Vec<Meanwhile>>;

  fn can_make_room(&self) -> bool {
    false
  }

  fn wants_room(&self, _: Fullness) -> BoxFuture<'_, bool> {
    Box::pin(async { false })
  }

  fn make_room(&self) -> BoxFuture<'_, ()> {
    Box::pin(async {})
  }
}

/// In tokens, as far as the agent knows it itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fullness {
  /// With what its tools have answered since its last request.
  pub holds: Option<u64>,
  pub fits: Option<u64>,
}

#[derive(Clone, Default)]
pub struct Mail(Option<Arc<dyn Letters>>);

impl Mail {
  pub fn new(letters: impl Letters) -> Self {
    Self(Some(Arc::new(letters)))
  }

  pub fn is_empty(&self) -> bool {
    self.0.as_ref().is_none_or(|letters| letters.is_empty())
  }

  pub fn is_steered(&self) -> bool {
    self.0.as_ref().is_some_and(|letters| letters.is_steered())
  }

  /// Gives nothing a second time in the same turn. What [`Steps::took`] does not name before the turn is over goes to
  /// whoever works next.
  pub async fn waiting(&self) -> Vec<Meanwhile> {
    match &self.0 {
      Some(letters) => letters.give().await,
      None => Vec::new(),
    }
  }

  /// If not, the agent has to shorten its conversation itself.
  pub fn can_make_room(&self) -> bool {
    self.0.as_ref().is_some_and(|letters| letters.can_make_room())
  }

  /// To be asked at the end of a step, once all of it was sent. After a yes comes [`Self::make_room`].
  pub async fn wants_room(&self, full: Fullness) -> bool {
    match &self.0 {
      Some(letters) => letters.wants_room(full).await,
      None => false,
    }
  }

  /// The memory of the chat is written meanwhile. If that succeeds, this never comes back: the agent is dropped, and the turn
  /// goes on with another run of it. Otherwise the agent goes on as it is.
  pub async fn make_room(&self) {
    if let Some(letters) = &self.0 {
      letters.make_room().await;
    }
  }
}

pub struct Steps {
  tools: Arc<dyn Toolbox>,
  events: mpsc::Sender<Event>,
  renewed: Option<Box<Renewed>>,
  mail: Mail,
  last_looks: mpsc::UnboundedSender<LastLook>,
}

type Renewed = dyn Fn(UsedLimit) + Send + Sync;

impl Steps {
  pub async fn send(&self, step: Step) {
    if matches!(step, Step::SumsUp(SumsUp::Done)) {
      self.tools.context_changed();
    }
    let _ = self.events.send(Event::Step(step)).await;
  }

  pub fn mail(&self) -> &Mail {
    &self.mail
  }

  /// It then stands in the chat behind all steps that were sent before this.
  pub async fn took(&self, message: u64) {
    let _ = self.events.send(Event::Took(message)).await;
  }

  /// Each of `messages` is still there until it was told, for this can be dropped halfway.
  async fn took_all(&self, messages: &mut Vec<u64>) {
    while let Some(message) = messages.first() {
      self.took(*message).await;
      messages.remove(0);
    }
  }

  fn guard<T: Unsettled>(&self, work: T) -> Guarded<T> {
    Guarded {
      work: Some(work),
      last_looks: self.last_looks.clone(),
    }
  }

  /// No step, for it belongs to the account and not to the conversation.
  pub fn renew(&self, limit: UsedLimit) {
    if let Some(renewed) = &self.renewed {
      renewed(limit);
    }
  }

  pub fn renewing(self, renewed: impl Fn(UsedLimit) + Send + Sync + 'static) -> Self {
    Self {
      renewed: Some(Box::new(renewed)),
      ..self
    }
  }
}

type LastLook = BoxFuture<'static, Vec<u64>>;

/// An agent can be dropped after a message was on its way to a program, and before anybody has seen that it arrived.
trait Unsettled: Send + 'static {
  /// The look names the messages that have arrived and that nobody was told of. What runs is told to end before this comes
  /// back, and `None` means that no message is on its way.
  fn settle(self) -> Option<LastLook>;
}

/// If it is dropped, the turn ends only after the last look.
struct Guarded<T: Unsettled> {
  work: Option<T>,
  last_looks: mpsc::UnboundedSender<LastLook>,
}

impl<T: Unsettled> Guarded<T> {
  fn get(&mut self) -> &mut T {
    self.work.as_mut().expect("it is taken out only when this is dropped")
  }
}

impl<T: Unsettled> Drop for Guarded<T> {
  fn drop(&mut self) {
    if let Some(look) = self.work.take().and_then(T::settle) {
      let _ = self.last_looks.send(look);
    }
  }
}

/// The last event is the end, whatever happens. Dropping the receiver stops the turn too.
pub fn start(agent: Arc<dyn Agent>, turn: Turn, stop: CancellationToken) -> mpsc::Receiver<Event> {
  start_with_mail(agent, turn, Mail::default(), stop)
}

pub fn start_with_mail(
  agent: Arc<dyn Agent>,
  turn: Turn,
  mail: Mail,
  stop: CancellationToken,
) -> mpsc::Receiver<Event> {
  let (events, received) = mpsc::channel(64);
  let (last_looks, mut to_look) = mpsc::unbounded_channel();
  let steps = Steps {
    tools: turn.tools.clone(),
    events: events.clone(),
    renewed: None,
    mail,
    last_looks,
  };
  tokio::spawn(async move {
    // The agent is called, run and dropped in here, so that a panic in any of the three is caught.
    let work = async {
      // `select!` drops the agent's future before it goes on, so the end comes after everything was stopped.
      tokio::select! {
        biased;
        () = stop.cancelled() => Some(End::Stopped),
        () = events.closed() => None,
        done = agent.run(turn, steps) => Some(done.map_or_else(End::Failed, |_| End::Done)),
      }
    };
    let end = AssertUnwindSafe(work)
      .catch_unwind()
      .await
      .unwrap_or_else(|_| Some(End::Failed(AgentError::Failed(told!("agent.fault")))));
    if let Some(end) = end {
      while let Ok(look) = to_look.try_recv() {
        let look = timeout(LONGEST_LAST_LOOK, AssertUnwindSafe(look).catch_unwind());
        for message in look.await.ok().and_then(Result::ok).unwrap_or_default() {
          let _ = events.send(Event::Took(message)).await;
        }
      }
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
  let server = server.map_err(|error| AgentError::Failed(told!("agent.no_tools", agent = name, why = &error)))?;
  Ok((server.access().clone(), Some(server)))
}
