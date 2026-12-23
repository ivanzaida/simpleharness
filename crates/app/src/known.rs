//! What the window knows: all that the runner has said, and what the person has begun here. Every part of the window reads
//! it from here, and whoever wants something of the runner asks through it.
//!
//! What more than one screen has to find out, such as which agents there are or what helps an account, is found out here and
//! nowhere else. What reads a signal says so: a component that calls it in `render` renders again when the answer changes.

mod accounts;
mod busy;
mod chats;
mod connection;
mod remembered;

pub use busy::Busy;

use std::any::{Any, TypeId};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Deref;
use std::sync::{Arc, Mutex, Weak};

use lurq::core::{Effect, Signal};
use serde::{Deserialize, Serialize};
use simpleharness_link::agent::{Limit, Model, Standing};
use simpleharness_link::approval::Mode;
use simpleharness_link::changes::Edited;
use simpleharness_link::chat::{Begun, ChatId, Listed};
use simpleharness_link::messages::{Ask, Refusal, Reply, Shown, With};
use simpleharness_link::project::Surroundings;
use simpleharness_link::runner::Runner;
use simpleharness_link::server::ServerStatus;
use simpleharness_link::settings::{Account, AgentKind, NewAccount, Settings, deepseek};
use simpleharness_link::task::Task;
use simpleharness_link::turn::{FailureKind, Image};
use tokio::runtime::Handle;
use tokio_util::task::TaskTracker;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::words;

use crate::outside::Outside;
use crate::place::{Place, Places, Side};
use crate::story::{Asked, Context, Helper, Key, Line};

/// All of it. There is one for a window.
#[derive(Clone)]
pub struct Known(Arc<Inner>);

struct Inner {
  clock: Clock,
  outside: Arc<dyn Outside>,
  places: Places,
  side: Side,
  runtime: Handle,
  doing: TaskTracker,
  connection: Signal<Connection>,
  has_begun: Signal<bool>,
  settings: Signal<Arc<Settings>>,
  servers: Signal<Arc<[ServerStatus]>>,
  limits: Signal<Arc<[Limit]>>,
  chats: Signal<Arc<[Arc<Shown>]>>,
  shown: Signal<OpenChat>,
  signing_in: Signal<Arc<[SigningIn]>>,
  remembered: Remembered,
  line: connection::Line,
  open: chats::Open,
  asked: accounts::Asked,
  rules: Mutex<Vec<Effect>>,
}

/// How it stands with the runner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Connection {
  /// It is being reached, and not for long yet: nothing has to be said about it.
  Starting,
  There,
  /// It is being reached, for more than a second already.
  Again,
  /// It cannot be reached, and nobody tries.
  Gone {
    /// The whole of it, for the person.
    why: String,
  },
}

/// What the runner has said to a question, as far as it has.
#[derive(Clone, Debug, PartialEq)]
pub enum Said<T> {
  Asking,
  Is(T),
  Refused(Refusal),
}

impl Known {
  pub(crate) fn new(
    runner: Arc<dyn Runner>,
    clock: Clock,
    outside: Arc<dyn Outside>,
    places: Places,
    side: Side,
    runtime: Handle,
  ) -> Self {
    let settings = Signal::new(Arc::new(Settings::default()));
    let known = Self(Arc::new_cyclic(|inner| {
      let first = OpenChat::new(inner.clone(), None);
      Inner {
        clock,
        outside,
        places,
        side,
        runtime,
        doing: TaskTracker::new(),
        connection: Signal::new(Connection::Starting),
        has_begun: Signal::new(false),
        settings,
        servers: Signal::new(Arc::default()),
        limits: Signal::new(Arc::default()),
        chats: Signal::new(Arc::default()),
        shown: Signal::new(first.clone()),
        signing_in: Signal::new(Arc::default()),
        remembered: Remembered::default(),
        line: connection::Line::default(),
        open: chats::Open::new(first),
        asked: accounts::Asked::default(),
        rules: Mutex::default(),
      }
    }));
    let follow = {
      let known = Arc::downgrade(&known.0);
      Effect::new(move || {
        let Some(known) = known.upgrade().map(Self) else {
          return;
        };
        let place = known.0.places.now().get();
        // A new chat without a project is one of the first, once there is a first.
        let first = match &place {
          Place::NewChat { project: None } => known
            .0
            .settings
            .get()
            .projects
            .first()
            .map(|first| first.folder.clone()),
          _ => None,
        };
        chats::show(&known, place, first);
      })
    };
    lock(&known.0.rules).push(follow);
    connection::begin(&known, runner);
    known
  }

  /// How it stands with the runner.
  pub fn connection(&self) -> &Signal<Connection> {
    &self.0.connection
  }

  /// Whether the runner can be asked. Reads a signal.
  pub fn is_there(&self) -> bool {
    self.0.connection.with(|connection| *connection == Connection::There)
  }

  /// Whether the runner has been there since the window was opened. Until then there is nothing to show.
  pub fn has_begun(&self) -> &Signal<bool> {
    &self.0.has_begun
  }

  /// Tries once more to reach a runner that is `Gone`.
  pub fn try_again(&self) {
    connection::try_again(self);
  }

  /// Asks the runner. What keeps the question from reaching it, or the answer from coming back, is a refusal too. Its
  /// sentence can be shown as it is.
  pub async fn ask(&self, ask: Ask) -> Result<Reply, Refusal> {
    let answer = connection::ask(self, ask).await;
    answer.map_err(|Refusal { kind, sentence }| Refusal {
      kind,
      sentence: words::sentence(&sentence),
    })
  }

  /// Does something that takes a while. The window waits for it for a moment before it is gone, so that what was asked last
  /// still reaches the runner.
  pub(crate) fn spawn(&self, what: impl Future<Output = ()> + Send + 'static) {
    self.0.doing.spawn_on(what, &self.0.runtime);
  }

  /// The window is closed: saves what is to be found again, and waits until everything that was begun is done.
  pub async fn leave(&self) {
    remembered::save(self).await;
    self.0.doing.close();
    self.0.doing.wait().await;
  }

  /// All that is set, without an account that is only being tried.
  pub fn settings(&self) -> &Signal<Arc<Settings>> {
    &self.0.settings
  }

  pub fn servers(&self) -> &Signal<Arc<[ServerStatus]>> {
    &self.0.servers
  }

  /// The accounts that are at their limit. `limit` finds one.
  pub fn limits(&self) -> &Signal<Arc<[Limit]>> {
    &self.0.limits
  }

  /// All chats of all projects, also those that are put away and those of a project that is not in the list any more, the
  /// one last used first. One that has not changed is the same `Arc`.
  pub fn chats(&self) -> &Signal<Arc<[Arc<Shown>]>> {
    &self.0.chats
  }

  /// The chat on the page, or while the settings are there the last one that was. It can be one that has not begun.
  pub fn shown(&self) -> &Signal<OpenChat> {
    &self.0.shown
  }

  pub fn remembered(&self) -> &Remembered {
    &self.0.remembered
  }
}

/// An agent with its accounts, as lists show them.
#[derive(Clone, Debug, PartialEq)]
pub struct Agent {
  pub kind: AgentKind,
  /// In the order that the person gave them.
  pub accounts: Vec<Account>,
}

/// An account that has to wait.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AtLimit {
  /// Until when, in milliseconds since 1970, if the agent has said so.
  pub until: Option<u64>,
  /// The model, if only that one is used up: `Opus`.
  pub model: Option<String>,
}

/// What helps an account that does not work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mend {
  SignIn,
  ReplaceKey,
  AddKey,
  Install,
}

impl Mend {
  /// What stands on its button.
  pub fn label(self) -> &'static str {
    match self {
      Self::SignIn => "Sign in",
      Self::ReplaceKey => "Replace key",
      Self::AddKey => "Add key",
      Self::Install => "How to install",
    }
  }
}

impl Known {
  /// Every agent with its accounts: Claude Code, Codex and DeepSeek, also without an account, then the APIs that the person
  /// has added. Reads a signal.
  pub fn agents(&self) -> Vec<Agent> {
    let mut agents: Vec<Agent> = [
      AgentKind::ClaudeCode { own_folder: true },
      AgentKind::Codex { own_folder: true },
      deepseek(),
    ]
    .into_iter()
    .map(|kind| Agent {
      kind,
      accounts: Vec::new(),
    })
    .collect();
    for account in &self.0.settings.get().accounts {
      let name = account.agent.name();
      match agents.iter_mut().find(|agent| agent.kind.name() == name) {
        Some(agent) => {
          // The address and the rest are as they are set, and not as we would begin.
          if agent.accounts.is_empty() {
            agent.kind = account.agent.clone();
          }
          agent.accounts.push(account.clone());
        }
        None => agents.push(Agent {
          kind: account.agent.clone(),
          accounts: vec![account.clone()],
        }),
      }
    }
    agents
  }

  /// Whether an account, or this model of it, is at its limit now. Reads signals.
  pub fn limit(&self, account: &str, model: Option<&str>) -> Option<AtLimit> {
    let limits = self.0.limits.get();
    let own = limits.iter().filter(|limit| limit.account == account);
    let is_this = |of: &str| {
      let name = model.and_then(|model| self.listed_name(account, model));
      let of = of.to_lowercase();
      [model.map(str::to_owned), name]
        .into_iter()
        .flatten()
        .any(|name| name.to_lowercase().contains(&of))
    };
    let is_over = |until: u64| until <= self.0.clock.by_the_minute();
    let at_limit = own
      .filter(|limit| !limit.until.is_some_and(is_over))
      .filter(|limit| limit.model.as_deref().is_none_or(is_this))
      // The whole account counts more than one of its models.
      .min_by_key(|limit| limit.model.is_some())?;
    Some(AtLimit {
      until: at_limit.until,
      model: at_limit.model.clone(),
    })
  }

  /// What helps an account, if it does not work and something helps. Reads signals.
  pub fn mends(&self, account: &str) -> Option<Mend> {
    match self.standing(account).get() {
      Said::Refused(refusal) => self.mend(account, &refusal.kind),
      _ => None,
    }
  }

  /// What helps an account after something has failed with it in this way. Reads a signal.
  pub fn mend(&self, account: &str, failure: &FailureKind) -> Option<Mend> {
    match failure {
      FailureKind::NotInstalled => Some(Mend::Install),
      FailureKind::SignedOut => Some(Mend::SignIn),
      FailureKind::KeyRefused => {
        let has_key = self
          .0
          .settings
          .with(|settings| settings.account(account).is_some_and(|account| account.key.is_some()));
        Some(if has_key { Mend::ReplaceKey } else { Mend::AddKey })
      }
      _ => None,
    }
  }

  /// How a model of an account is called: `GPT-6.3-Astra`. Without a model it is the one that the account begins with, and
  /// nothing if that is not known yet. Reads signals.
  pub fn model_name(&self, account: &str, model: Option<&str>) -> Option<String> {
    let settings = self.0.settings.get();
    let own = settings.account(account);
    match model.or_else(|| own?.model.as_deref()) {
      Some(model) => Some(self.listed_name(account, model).unwrap_or_else(|| model.to_owned())),
      None => match self.models(account).get() {
        // The first one is the default.
        Said::Is(models) => models.first().map(|model| model.name.clone()),
        _ => None,
      },
    }
  }

  fn listed_name(&self, account: &str, model: &str) -> Option<String> {
    let Said::Is(models) = self.models(account).get() else {
      return None;
    };
    let listed = models.iter().find(|listed| listed.id == model)?;
    Some(listed.name.clone())
  }

  /// Who an account is signed in as and whether it works. The runner is asked when somebody first wants to know.
  pub fn standing(&self, account: &str) -> Signal<Said<Standing>> {
    accounts::standing(self, account)
  }

  /// The models of an account, the default first, asked for in the same way. An API can have none to tell.
  pub fn models(&self, account: &str) -> Signal<Said<Arc<[Model]>>> {
    accounts::models(self, account)
  }

  /// Asks for the standing and the models of an account once more, such as after something was mended outside.
  pub fn ask_again(&self, account: &str) {
    accounts::ask_again(self, account);
  }
}

/// Who or what is signed in in the browser.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SignInTo {
  /// By its id.
  Account(String),
  /// By its name.
  Server(String),
}

/// A sign-in that this window has begun.
#[derive(Clone, Debug, PartialEq)]
pub struct SigningIn {
  pub to: SignInTo,
  /// What came of it, if it went wrong. Until then the browser is waited for.
  pub refused: Option<Refusal>,
}

impl Known {
  /// What this window waits for in the browser, and what went wrong there. One that went well is no longer among them.
  pub fn signing_in(&self) -> &Signal<Arc<[SigningIn]>> {
    &self.0.signing_in
  }

  /// The sign-in of this account or server, if there is one. Reads a signal.
  pub fn sign_in_of(&self, to: &SignInTo) -> Option<SigningIn> {
    let all = self.0.signing_in.get();
    all.iter().find(|signing_in| signing_in.to == *to).cloned()
  }

  /// Begins to sign in. The browser opens, and `signing_in` says how it goes on.
  pub fn sign_in(&self, to: SignInTo) {
    accounts::sign_in(self, to);
  }

  /// Gives a sign-in up, or takes away what it says after it went wrong.
  pub fn cancel(&self, to: &SignInTo) {
    accounts::cancel(self, to);
  }

  /// Adds an account to see whether it works. It is in no list until it is kept.
  pub async fn try_account(&self, account: NewAccount) -> Result<Trying, Refusal> {
    accounts::try_account(self, account).await
  }
}

/// An account that was added to see whether it works. When this is dropped the account is removed again, unless it was kept.
pub struct Trying {
  known: Known,
  account: String,
  is_kept: bool,
}

impl Trying {
  /// The id of the account, to ask for its standing or to sign in to it.
  pub fn account(&self) -> &str {
    &self.account
  }

  /// It works, and from now on it is an account like the others.
  pub fn keep(mut self) {
    self.is_kept = true;
    accounts::keep(&self.known, &self.account);
  }
}

impl Drop for Trying {
  fn drop(&mut self) {
    if !self.is_kept {
      accounts::give_up(&self.known, &self.account);
    }
  }
}

/// What the window has of one chat, or of one that has not begun. Everything in it is a signal of its own, so that whoever
/// shows a part of it renders only with that part.
#[derive(Clone)]
pub struct OpenChat(Arc<OpenParts>);

pub struct OpenParts {
  /// The window's own number for it, which it has from the beginning and keeps when it gets one from the runner.
  pub identity: u64,
  /// The runner's number. None as long as nothing was said in it.
  pub number: Signal<Option<ChatId>>,
  /// The folder of its project. None only as long as there is no project.
  pub project: Signal<Option<String>>,

  /// Its place in the list, with its name, its mode and what goes on in it. None as long as it has not begun.
  pub listed: Signal<Option<Arc<Shown>>>,
  pub opening: Signal<Opening>,
  pub lines: Signal<Arc<[Arc<Line>]>>,
  /// The questions that wait for the person, the oldest first.
  pub asked: Signal<Arc<[Arc<Asked>]>>,
  pub helpers: Signal<Arc<[Arc<Helper>]>>,
  /// Its commands.
  pub tasks: Signal<Arc<[Arc<Task>]>>,
  /// The files that are not as they were before the chat changed them.
  pub files: Signal<Arc<[Arc<Edited>]>>,
  pub context: Signal<Arc<[Context]>>,
  /// Who works on the last turn, or did.
  pub answers: Signal<Option<Arc<Begun>>>,
  /// What the agents find in the project. None as long as the runner has not said it.
  pub surroundings: Signal<Option<Arc<Surroundings>>>,

  /// Who is to answer the next message, if the person has chosen. `goes_with` says who does.
  pub chosen: Signal<Option<With>>,
  /// The mode that the person has chosen for a chat that has not begun. `mode` says which one it has.
  pub chosen_mode: Signal<Option<Mode>>,
  pub draft: Draft,
  /// Whether the draft is on its way to the runner, and not in the chat yet.
  pub sending: Signal<bool>,
  /// What the runner has refused in this chat and that has no place of its own. It stands above the message box until the
  /// person closes it.
  pub refused: Signal<Option<Refusal>>,

  known: Weak<Inner>,
  keeping: Mutex<chats::Keeping>,
  own: Mutex<HashMap<(TypeId, Key), Box<dyn Any + Send + Sync>>>,
}

/// Whether what the runner has of a chat is here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opening {
  Reading,
  /// All that there was when it was opened. A chat that has not begun is there as well.
  There,
  Lost {
    why: String,
  },
}

/// What the person has written and not sent.
#[derive(Clone)]
pub struct Draft {
  pub text: Signal<String>,
  pub pictures: Signal<Arc<[Image]>>,
}

/// Whether the person has opened a line or folded it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fold {
  /// It is as a line of its kind begins.
  #[default]
  AsItBegins,
  Open,
  Folded,
}

impl Deref for OpenChat {
  type Target = OpenParts;

  fn deref(&self) -> &OpenParts {
    &self.0
  }
}

/// Two are the same only if they are one: all that is in it changes by itself.
impl PartialEq for OpenChat {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

impl OpenChat {
  fn new(known: Weak<Inner>, number: Option<ChatId>) -> Self {
    let opening = match number {
      Some(_) => Opening::Reading,
      None => Opening::There,
    };
    Self(Arc::new(OpenParts {
      identity: chats::next_identity(),
      number: Signal::new(number),
      project: Signal::new(None),
      listed: Signal::new(None),
      opening: Signal::new(opening),
      lines: Signal::new(Arc::default()),
      asked: Signal::new(Arc::default()),
      helpers: Signal::new(Arc::default()),
      tasks: Signal::new(Arc::default()),
      files: Signal::new(Arc::default()),
      context: Signal::new(Arc::default()),
      answers: Signal::new(None),
      surroundings: Signal::new(None),
      chosen: Signal::new(None),
      chosen_mode: Signal::new(None),
      draft: Draft {
        text: Signal::new(String::new()),
        pictures: Signal::new(Arc::default()),
      },
      sending: Signal::new(false),
      refused: Signal::new(None),
      known,
      keeping: Mutex::default(),
      own: Mutex::default(),
    }))
  }

  /// What the next message goes with: what the person has chosen, else what the last turn went with, else what the project
  /// begins with. Nothing if there is no account. Reads signals.
  pub fn goes_with(&self) -> Option<With> {
    let known = Known(self.known.upgrade()?);
    let settings = known.0.settings.get();
    let is_there = |with: &With| settings.account(&with.account).is_some();
    let last = self.answers.get().map(|last| With {
      account: last.account.clone(),
      model: last.model.clone(),
      effort: last.effort.clone(),
    });
    let chosen = self.chosen.get().filter(is_there).or(last.filter(is_there));
    chosen.or_else(|| {
      let project = self.project.get().unwrap_or_default();
      let account = settings.beginning(&project).account?;
      Some(With {
        account: account.id.clone(),
        model: account.model.clone(),
        effort: account.effort.clone(),
      })
    })
  }

  /// How much an agent may do in it without asking. Reads signals.
  pub fn mode(&self) -> Mode {
    if let Some(listed) = self.listed.get() {
      return listed.chat.mode;
    }
    self.chosen_mode.get().unwrap_or_else(|| {
      let project = self.project.get().unwrap_or_default();
      let known = self.known.upgrade();
      known.map_or_else(Mode::default, |known| known.settings.get().beginning(&project).mode)
    })
  }

  /// Sends what is written. `sending` says that it is on its way, and `refused` why it was not taken. Then everything is as
  /// it was, in a new chat too.
  pub fn send(&self) {
    chats::send(self);
  }

  /// Stops the agent that works here, or takes back a message that is on its way.
  pub fn stop(&self) {
    chats::stop(self);
  }

  /// Lets the agent that the message box shows answer the last message once more.
  pub fn try_again(&self) {
    chats::try_again(self);
  }

  /// Whether the person has opened or folded a line. It is kept as long as the window has the chat.
  pub fn fold(&self, line: Key) -> Signal<Fold> {
    self.own(line)
  }

  /// Something that a part of the window keeps with this chat, such as where it was scrolled to or a question that is half
  /// answered. It is found again by its type and by what it belongs to, and kept as long as the window has the chat.
  pub fn own<T: Default + Send + Sync + 'static>(&self, of: Key) -> Signal<T> {
    let mut own = lock(&self.own);
    let kept = own
      .entry((TypeId::of::<T>(), of))
      .or_insert_with(|| Box::new(Signal::new(T::default())));
    kept
      .downcast_ref::<Signal<T>>()
      .expect("it is kept by its type")
      .clone()
  }
}

/// What is found again after the next start of the window, besides the places, the sidebar, the details, the pinned panes,
/// and what was written and not sent, which is in the `draft` of each chat.
#[derive(Clone)]
pub struct Remembered {
  /// Whether it has been read, or there is nothing to read. The window is not shown before that.
  pub is_read: Signal<bool>,
  pub window: Signal<Option<WindowPlace>>,
  pub seen: Signal<Arc<Seen>>,
  /// The folders of the projects whose chats are folded away.
  pub folded: Signal<Arc<BTreeSet<String>>>,
  /// What messages went with, the last one first and each once.
  pub used: Signal<Arc<[With]>>,
  /// The models that were typed for an API that lists none, by its name, the last one first.
  pub typed: Signal<Arc<BTreeMap<String, Vec<String>>>>,
}

impl Default for Remembered {
  fn default() -> Self {
    Self {
      is_read: Signal::new(false),
      window: Signal::new(None),
      seen: Signal::new(Arc::default()),
      folded: Signal::new(Arc::default()),
      used: Signal::new(Arc::default()),
      typed: Signal::new(Arc::default()),
    }
  }
}

/// Where the window was, as lurq says it. All of it is in the pixels that the screens have, whatever they are scaled by.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowPlace {
  pub x: i32,
  pub y: i32,
  pub width: u32,
  pub height: u32,
  pub is_maximized: bool,
}

/// When the person last looked at each chat.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Seen {
  /// What happened before this counts as seen. All times are in milliseconds since 1970.
  pub all_before: u64,
  pub chats: BTreeMap<ChatId, u64>,
}

impl Seen {
  /// Whether the person knows what last happened in a chat.
  pub fn knows(&self, chat: &Listed) -> bool {
    let seen = self.chats.get(&chat.id).copied().unwrap_or_default();
    chat.changed <= seen.max(self.all_before)
  }
}

/// Our locks are never held while something can panic that others have to know of.
fn lock<T>(what: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
  what.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
