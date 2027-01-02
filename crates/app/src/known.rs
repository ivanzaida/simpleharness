mod accounts;
mod busy;
mod changing;
mod chats;
mod coming_back;
pub(crate) mod connection;
mod for_all;
mod installs;
mod looks;
mod notices;
mod remembered;
mod suggesting;
mod terminals;
mod usage;
mod worktrees;

pub use accounts::{Last, too_old};
pub use busy::Busy;
pub use changing::{Held, Is};
pub use for_all::ForAll;
pub use installs::{Ended, Installing};
pub use simpleharness_link::sign_in::SignInTo;
pub use terminals::Terminals;
pub use usage::{Room, allowances};
pub use worktrees::{Again, Choice, makes_worktree};

use std::any::{Any, TypeId};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::iter::successors;
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, Weak};

use lurq::app::window::WindowHandle;
use lurq::core::{Effect, Memo, Signal};
use serde::{Deserialize, Serialize};
use simpleharness_link::agent::{AccountUsage, Checked, Limit, Model, Standing};
use simpleharness_link::approval::Mode;
use simpleharness_link::changes::Edited;
use simpleharness_link::chat::{Begun, ChatId, Listed, Message, Now, Suggestion, Waiting};
use simpleharness_link::commands::Command;
use simpleharness_link::crash::Crash;
use simpleharness_link::goal::{Goal, OfGoal};
use simpleharness_link::install::{Install, Program};
use simpleharness_link::later::{Planned, When};
use simpleharness_link::mail::{HeldFile, NotRead};
use simpleharness_link::messages::{Ask, Refusal, Reply, Shown, TakenOut, Until, With};
use simpleharness_link::notice::Notice;
use simpleharness_link::project::{Origin, Surroundings};
use simpleharness_link::runner::Runner;
use simpleharness_link::server::{ServerStatus, Switches};
use simpleharness_link::settings::{Account, AgentKind, NewAccount, Settings, deepseek};
use simpleharness_link::storage::Storage;
use simpleharness_link::task::Task;
use simpleharness_link::told::Told;
use simpleharness_link::turn::{FailureKind, Image};
use simpleharness_link::update::Update;
use simpleharness_link::worktree::{Worktree, WorktreeId};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::signals::set;
use simpleharness_ui::waiting::Holds;
use tokio::runtime::Handle;
use tokio_util::task::{AbortOnDropHandle, TaskTracker};

use crate::chat::attached::Kept;
use crate::chat::message_box::through::PlaceAmongSent;
use crate::known::usage::UsedUp;
use crate::outside::Outside;
use crate::place::{ChatHere, Place, Places, Side};
use crate::story::{Asked, AtWork, Context, Decided, Helper, Key, Line, Queued, Turn};
use crate::web::agent::Wanted;

#[derive(Clone)]
pub struct Known(Arc<Inner>);

struct Inner {
  name_here: Mutex<Option<Arc<str>>>,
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
  held: Signal<Arc<[HeldFile]>>,
  not_read: Signal<Arc<[NotRead]>>,
  limits: Signal<Arc<[Limit]>>,
  usage: Signal<Arc<[AccountUsage]>>,
  used_up: Memo<Arc<[UsedUp]>>,
  update: Signal<Arc<Update>>,
  storage: Signal<Option<Arc<Storage>>>,
  runner: Arc<dyn Runner>,
  crash: Signal<Option<Arc<Crash>>>,
  chats: Signal<Arc<[Arc<Shown>]>>,
  there: Signal<Option<Arc<BTreeSet<ChatId>>>>,
  origins: Signal<Arc<BTreeMap<String, Option<Origin>>>>,
  named: Signal<Arc<[ProjectThere]>>,
  shown: Signal<OpenChat>,
  signing_in: Signal<Arc<[SigningIn]>>,
  installs: Signal<Arc<[Installing]>>,
  receptions: coming_back::Receptions,
  remembered: Remembered,
  owed: for_all::Owed,
  kept_with: KeptWith,
  terminals: Terminals,
  line: connection::Line,
  open: chats::Open,
  asked: accounts::Asked,
  worktrees: worktrees::OfRunner,
  looking: Mutex<Option<AbortOnDropHandle<()>>>,
  suggesting: Mutex<Option<AbortOnDropHandle<()>>>,
  in_pages: OnceLock<HearsOfPages>,
  rules: Mutex<Vec<Effect>>,
}

/// Who keeps how the window was left, with its drafts and with what was seen.
#[derive(Clone)]
pub(crate) enum KeptWith {
  ItsRunner,
  /// The runner of this computer, for a window that works with another one as well.
  RunnerHere {
    here: Known,
    computer: Arc<str>,
  },
  Nobody,
}

/// Also of a computer that has not been reached since the window began.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectThere {
  pub folder: String,
  #[serde(default)]
  pub origin: Option<Origin>,
}

type HearsOfPages = Box<dyn Fn(Wanted) + Send + Sync>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Connection {
  Starting,
  There,
  /// For more than a second already: before that it is `Starting`, also after the runner was lost.
  Again,
  Gone {
    why: Told,
  },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Said<T> {
  Asking,
  Is(T),
  Refused(Refusal),
}

impl Said<Checked> {
  pub fn works(&self) -> Option<&Standing> {
    match self {
      Self::Is(checked) => checked.standing.as_ref().ok(),
      Self::Asking | Self::Refused(_) => None,
    }
  }

  pub fn refusal(&self) -> Option<&Refusal> {
    match self {
      Self::Is(checked) => checked.standing.as_ref().err(),
      Self::Refused(refusal) => Some(refusal),
      Self::Asking => None,
    }
  }
}

impl Known {
  pub(crate) fn new(
    runner: Arc<dyn Runner>,
    clock: Clock,
    outside: Arc<dyn Outside>,
    places: Places,
    side: Side,
    runtime: Handle,
    kept_with: KeptWith,
  ) -> Self {
    let settings = Signal::new(Arc::new(Settings::default()));
    let usage = Signal::new(Arc::default());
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
        held: Signal::new(Arc::default()),
        not_read: Signal::new(Arc::default()),
        limits: Signal::new(Arc::default()),
        used_up: usage::used_up(&usage),
        update: Signal::new(Arc::default()),
        storage: Signal::new(None),
        runner: runner.clone(),
        crash: Signal::new(None),
        usage,
        chats: Signal::new(Arc::default()),
        there: Signal::new(None),
        origins: Signal::new(Arc::default()),
        named: Signal::new(Arc::default()),
        shown: Signal::new(first.clone()),
        signing_in: Signal::new(Arc::default()),
        installs: Signal::new(Arc::default()),
        receptions: coming_back::Receptions::default(),
        remembered: Remembered::default(),
        owed: for_all::Owed::default(),
        kept_with,
        name_here: Mutex::default(),
        terminals: Terminals::default(),
        line: connection::Line::default(),
        open: chats::Open::new(first),
        asked: accounts::Asked::default(),
        worktrees: worktrees::OfRunner::default(),
        looking: Mutex::default(),
        suggesting: Mutex::default(),
        in_pages: OnceLock::new(),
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

  pub(crate) fn is_looked_at_in(&self, window: WindowHandle) {
    looks::begin(self, window.clone());
    suggesting::begin(self, window);
  }

  /// `false` also for a chat whose project is not in the list any more.
  pub fn has(&self, place: &Place) -> bool {
    remembered::is_there(self, place)
  }

  pub fn connection(&self) -> &Signal<Connection> {
    &self.0.connection
  }

  pub fn is_there(&self) -> bool {
    self.0.connection.with(|connection| *connection == Connection::There)
  }

  pub fn has_begun(&self) -> &Signal<bool> {
    &self.0.has_begun
  }

  /// The name of the computer whose runner this is, if it is not this one.
  pub fn elsewhere(&self) -> Option<&str> {
    let runner = &self.0.runner;
    (!runner.is_on_this_computer()).then(|| runner.name())
  }

  pub fn try_again(&self) {
    connection::try_again(self);
  }

  pub(crate) async fn works_in(&self, folder: PathBuf) -> Result<(), Refusal> {
    let works_in = self.0.runner.works_in(folder).await;
    works_in.map_err(connection::refusal)?;
    self.try_again();
    Ok(())
  }

  pub async fn ask(&self, ask: Ask) -> Result<Reply, Refusal> {
    connection::ask(self, ask).await
  }

  /// Also if the runner is only being started again: what is planned would go once it is there, without a window.
  pub(crate) async fn stop_all(&self, is_wanted: impl Fn() -> bool + Sync) -> Result<bool, Refusal> {
    connection::stop_all(self, is_wanted).await
  }

  pub(crate) fn spawn(&self, what: impl Future<Output = ()> + Send + 'static) {
    self.0.doing.spawn_on(what, &self.0.runtime);
  }

  /// What the other computers call this one. `None` if this is the runner here, or if nobody has told it yet.
  pub(crate) fn name_here(&self) -> Option<Arc<str>> {
    lock(&self.0.name_here).clone()
  }

  pub(crate) fn is_used_from(&self, name: &str) {
    *lock(&self.0.name_here) = (!name.is_empty()).then(|| name.into());
  }

  /// By the person, just now.
  pub(crate) fn is_used(&self) {
    let is_elsewhere = matches!(self.0.kept_with, KeptWith::RunnerHere { .. });
    self.tells(Ask::IsUsed { is_elsewhere });
  }

  pub(crate) fn clock(&self) -> &Clock {
    &self.0.clock
  }

  pub(crate) fn is_one_of_several(&self) {
    connection::is_one_of_several(self);
  }

  /// Of a chat on another computer, by the runner here. Without a notice and with 0 as the mark, whichever it shows goes.
  fn shows_notice(&self, chat: ChatId, notice: Option<Notice>, mark: u64) {
    if let (KeptWith::RunnerHere { here, computer }, Some(name)) = (&self.0.kept_with, self.elsewhere()) {
      here.tells(Ask::ShowNotice {
        computer: computer.to_string(),
        name: name.to_owned(),
        chat,
        notice,
        mark,
      });
    }
  }

  /// On its way when this returns, and nobody waits for what comes of it.
  pub(crate) fn tells(&self, ask: Ask) {
    let asked = connection::asking(self, ask);
    self.0.runtime.spawn(async move { drop(asked.await) });
  }

  /// `hears` is called on a thread that must not wait. Without anybody who hears no agent gets into a page.
  pub(crate) fn hears_of_pages(&self, hears: impl Fn(Wanted) + Send + Sync + 'static) {
    let _ = self.0.in_pages.set(Box::new(hears));
  }

  pub(crate) fn chat(&self, chat: ChatId) -> OpenChat {
    chats::chat(self, chat)
  }

  pub async fn begin_from(&self, chat: ChatId, until: Until) -> Result<(OpenChat, Option<Message>), Refusal> {
    chats::begin_from(self, chat, until).await
  }

  /// By itself only the draft of the chat that is shown is remembered.
  pub fn has_unsent(&self) {
    remembered::changed(self);
  }

  /// As [`Self::leave`], but the window goes on. What it is doing is not waited for, for this is a part of it.
  pub(crate) async fn leaves_for_a_moment(&self) {
    chats::put_back_all(self);
    remembered::save(self).await;
  }

  pub async fn leave(&self) {
    chats::put_back_all(self);
    remembered::save(self).await;
    self.0.doing.close();
    self.0.doing.wait().await;
    // What was still on its way, into the box or out of it, is there only now.
    chats::put_back_all(self);
    remembered::save(self).await;
    self.0.doing.wait().await;
  }

  /// Without the accounts that are only being tried.
  pub fn settings(&self) -> &Signal<Arc<Settings>> {
    &self.0.settings
  }

  pub fn projects(&self) -> Vec<ProjectThere> {
    let (has_begun, settings) = (self.0.has_begun.get(), self.0.settings.get());
    let (origins, named) = (self.0.origins.get(), self.0.named.get());
    if !has_begun {
      return named.to_vec();
    }
    // The runner reads them one after the other, and a project would stand alone in the list until it is its turn.
    let before = |folder: &str| named.iter().find(|own| own.folder == folder)?.origin.clone();
    let projects = settings.projects.iter().map(|own| ProjectThere {
      folder: own.folder.clone(),
      origin: origins.get(&own.folder).cloned().unwrap_or_else(|| before(&own.folder)),
    });
    projects.collect()
  }

  /// As soon as its runner is there, and also if that is long after this window.
  pub(crate) fn takes_over(&self, setting: ForAll) {
    for_all::takes_over(self, setting);
  }

  /// Nothing of it is kept here any more.
  pub(crate) fn is_forgotten(&self) {
    remembered::forget(self);
  }

  /// What was kept here of other computers that this one has no more to do with.
  pub(crate) fn forgets_others(&self) {
    connection::surely(self, Ask::ForgetOthers, |_| {});
  }

  pub fn has_no_account(&self) -> bool {
    self.0.settings.with(|settings| settings.accounts.is_empty())
  }

  pub fn servers(&self) -> &Signal<Arc<[ServerStatus]>> {
    &self.0.servers
  }

  pub fn held(&self) -> &Signal<Arc<[HeldFile]>> {
    &self.0.held
  }

  pub fn title_of(&self, chat: ChatId) -> Option<String> {
    self.0.chats.with(|chats| {
      let own = chats.iter().find(|shown| shown.chat.id == chat);
      own.map(|own| own.chat.title.clone())
    })
  }

  /// An archived chat is still known by its title, and nothing leads there.
  pub fn leads_to(&self, chat: ChatId) -> bool {
    let is_it = |shown: &Arc<Shown>| shown.chat.id == chat && !shown.chat.put_away;
    self.0.chats.with(|chats| chats.iter().any(is_it))
  }

  pub fn limits(&self) -> &Signal<Arc<[Limit]>> {
    &self.0.limits
  }

  pub fn crash(&self) -> &Signal<Option<Arc<Crash>>> {
    &self.0.crash
  }

  pub fn update(&self) -> &Signal<Arc<Update>> {
    &self.0.update
  }

  /// `None` where the data cannot be moved.
  pub fn storage(&self) -> &Signal<Option<Arc<Storage>>> {
    &self.0.storage
  }

  /// Also those that are put away and those of a project that is not in the list any more, the one last used first.
  pub fn chats(&self) -> &Signal<Arc<[Arc<Shown>]>> {
    &self.0.chats
  }

  /// Also those that no list shows. `None` until the runner has told.
  pub(crate) fn there(&self) -> &Signal<Option<Arc<BTreeSet<ChatId>>>> {
    &self.0.there
  }

  /// While the settings are there it is still the chat that was there before them.
  pub fn shown(&self) -> &Signal<OpenChat> {
    &self.0.shown
  }

  pub fn remembered(&self) -> &Remembered {
    &self.0.remembered
  }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Agent {
  pub kind: AgentKind,
  pub accounts: Vec<Account>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AtLimit {
  /// In milliseconds since 1970. `None` if the agent has not said it.
  pub until: Option<u64>,
  /// `None` if the whole account is used up.
  pub model: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mend {
  SignIn,
  ReplaceKey,
  AddKey,
  Install,
}

impl Mend {
  pub fn label(self, words: &Words) -> Arc<str> {
    words.t(match self {
      Self::SignIn => "common.sign_in",
      Self::ReplaceKey => "common.replace_key",
      Self::AddKey => "common.add_key",
      Self::Install => "common.how_to_install",
    })
  }
}

impl Known {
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
          // The kind has the address in it, and that can have been set to another than ours.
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

  pub fn limit(&self, account: &str, model: Option<&str>) -> Option<AtLimit> {
    let is_over = |until: u64| until <= self.0.clock.by_the_minute();
    let is_met = |limit: &Limit| {
      let Some(limited_as) = &limit.model else { return true };
      let Some(model) = model else { return false };
      limit.ran_as.iter().any(|ran| ran == model) || self.is_limited_as(limited_as, account, model)
    };
    let limits = self.0.limits.get();
    let own = limits.iter().filter(|limit| limit.account == account);
    let at_limit = own
      .filter(|limit| !limit.until.is_some_and(is_over))
      .filter(|limit| is_met(limit))
      // The whole account counts more than one of its models.
      .min_by_key(|limit| limit.model.is_some())?;
    Some(AtLimit {
      until: at_limit.until,
      model: at_limit.model.clone(),
    })
  }

  fn is_limited_as(&self, limited_as: &str, account: &str, model: &str) -> bool {
    let has_it = |name: &str| name.to_lowercase().contains(&limited_as.to_lowercase());
    let is_listed_so = |listed: Model| has_it(&listed.name) || listed.limited_as.as_deref() == Some(limited_as);
    has_it(model) || self.listed(account, model).is_some_and(is_listed_so)
  }

  pub fn mends(&self, account: &str) -> Option<Mend> {
    let standing = self.standing(account).get();
    self.mend(account, &standing.refusal()?.kind)
  }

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

  /// `None` for the only account of its agent, which the name of the agent says already.
  pub fn name_beside_others(&self, account: &str) -> Option<String> {
    let settings = self.0.settings.get();
    let own = settings.account(account)?;
    let is_other = |other: &Account| other.id != own.id && other.agent.name() == own.agent.name();
    settings.accounts.iter().any(is_other).then(|| own.name.clone())
  }

  pub fn model_name(&self, account: &str, model: Option<&str>) -> Option<String> {
    let settings = self.0.settings.get();
    let own = settings.account(account);
    match model.or_else(|| own?.model.as_deref()) {
      Some(model) => {
        let listed = self.listed(account, model);
        Some(listed.map_or_else(|| model.to_owned(), |listed| listed.name))
      }
      None => match self.models(account).get() {
        // The first one is the default.
        Said::Is(models) => models.first().map(|model| model.name.clone()),
        _ => None,
      },
    }
  }

  /// What an account does not say, such as one that is signed out, another one of its agent may know. None is asked for that
  /// while the account can still say it itself: each question can start a program.
  fn listed(&self, account: &str, model: &str) -> Option<Model> {
    let listed = |said: &Said<Arc<[Model]>>| match said {
      Said::Is(models) => models.iter().find(|listed| listed.id == model).cloned(),
      Said::Asking | Said::Refused(_) => None,
    };
    let own = self.models(account).get();
    listed(&own).or_else(|| {
      let settings = self.0.settings.get();
      let agent = settings.account(account)?.agent.name();
      let others = settings.accounts.iter().filter(|other| other.id != account);
      let others = others.filter(|other| other.agent.name() == agent);
      let mut said = others.map(|other| match own {
        Said::Asking => accounts::models_without_asking(self, &other.id),
        Said::Is(_) | Said::Refused(_) => self.models(&other.id),
      });
      said.find_map(|models| models.with(listed))
    })
  }

  /// Accounts of one agent mostly have the same models, so what was chosen stays until it is known that `account` lacks it.
  pub fn with_account(&self, with: &With, account: &str) -> With {
    let settings = self.0.settings.get();
    let Some(chosen) = settings.account(account).filter(|_| with.account != account) else {
      return With {
        account: account.to_owned(),
        ..with.clone()
      };
    };
    let before = settings
      .account(&with.account)
      .filter(|before| before.agent.name() == chosen.agent.name());
    let Some(before) = before else {
      return begins_with(chosen);
    };
    let kept = With {
      account: account.to_owned(),
      model: with.model.clone().or_else(|| self.default_model(before)),
      effort: match with.model {
        Some(_) => with.effort.clone(),
        // The runner fills in the effort of the account together with its model.
        None => with.effort.clone().or_else(|| before.effort.clone()),
      },
    };
    let is_lacking = match self.models(account).get() {
      Said::Is(models) => lacks(&models, &kept),
      _ => false,
    };
    // The runner would fill in the model of `chosen`, and `kept.effort` was meant for another.
    let is_another = kept.model.is_none() && chosen.model.is_some();
    match is_lacking || is_another {
      true => begins_with(chosen),
      false => kept,
    }
  }

  fn default_model(&self, account: &Account) -> Option<String> {
    account.model.clone().or_else(|| self.agent_default(&account.id))
  }

  fn with_default(&self, with: With) -> With {
    With {
      model: with.model.or_else(|| self.agent_default(&with.account)),
      ..with
    }
  }

  fn agent_default(&self, account: &str) -> Option<String> {
    match self.models(account).get() {
      Said::Is(models) => models.first().map(|model| model.id.clone()),
      _ => None,
    }
  }

  /// Asks the runner only the first time, and so does `models`: after that it takes `ask_again` or `keeps_new`.
  pub fn standing(&self, account: &str) -> Signal<Said<Checked>> {
    accounts::standing(self, account)
  }

  pub fn last_standing(&self, account: &str) -> Signal<Option<Last<Checked>>> {
    accounts::last_standing(self, account)
  }

  pub fn renew_all_but(&self, others: &[String]) {
    accounts::renew_all_but(self, others);
  }

  pub fn models(&self, account: &str) -> Signal<Said<Arc<[Model]>>> {
    accounts::models(self, account)
  }

  pub fn ask_again(&self, account: &str) {
    accounts::ask_again(self, account);
  }

  #[must_use]
  pub fn keeps_new(&self, shown: impl Fn() -> Vec<String> + Send + Sync + 'static) -> Effect {
    accounts::keeps_new(self, shown)
  }
}

fn as_begun(by: &Begun) -> With {
  With {
    account: by.account.clone(),
    model: by.model.clone(),
    effort: by.effort.clone(),
  }
}

fn begins_with(account: &Account) -> With {
  With {
    account: account.id.clone(),
    model: account.model.clone(),
    effort: account.effort.clone(),
  }
}

/// Some APIs list no models, and others none of the efforts. What a person has typed for those can be right.
fn lacks(models: &[Model], with: &With) -> bool {
  let model = match &with.model {
    Some(name) => models.iter().find(|model| model.id == *name),
    None => models.first(),
  };
  match model {
    Some(model) => {
      let is_there = |effort: &String| model.efforts.is_empty() || model.efforts.contains(effort);
      !with.effort.as_ref().is_none_or(is_there)
    }
    None => !models.is_empty(),
  }
}

impl Known {
  pub(crate) fn project_of_draft(&self) -> Option<String> {
    chats::project_of_draft(self)
  }

  pub(crate) fn move_new(&self, project: &str) -> bool {
    chats::move_new(self, project)
  }

  /// Another one from the moment its first message is taken.
  pub(crate) fn new_chat(&self) -> OpenChat {
    chats::new_chat(self)
  }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SigningIn {
  pub to: SignInTo,
  /// `None` while the browser is waited for. A sign-in that went well is no longer in `signing_in`.
  pub refused: Option<Refusal>,
}

impl Known {
  pub fn signing_in(&self) -> &Signal<Arc<[SigningIn]>> {
    &self.0.signing_in
  }

  pub fn sign_in_of(&self, to: &SignInTo) -> Option<SigningIn> {
    let all = self.0.signing_in.get();
    all.iter().find(|signing_in| signing_in.to == *to).cloned()
  }

  pub fn installing(&self, program: Program) -> Option<Installing> {
    installs::of(self, program)
  }

  pub fn installs(&self, install: Install) {
    installs::begin(self, install);
  }

  /// What is no longer in `signing_in` can also have been cancelled.
  pub fn times_signed_in(&self, to: &SignInTo) -> Signal<u64> {
    accounts::times_signed_in(self, to)
  }

  pub fn sign_in(&self, to: SignInTo) {
    self.sign_in_with(to, None);
  }

  pub fn sign_in_with(&self, to: SignInTo, method: Option<simpleharness_link::agent::LoginMethod>) {
    accounts::sign_in(self, to, method);
  }

  pub fn cancel(&self, to: &SignInTo) {
    accounts::cancel(self, to);
  }

  pub fn status_of_server(&self, server: &str) -> Option<ServerStatus> {
    accounts::status_of_server(self, server)
  }

  /// Ends once the news of it are there, and not yet with the answer: until then `servers` can say what was so before.
  pub async fn reconnect(&self, server: &str) -> Result<(), Refusal> {
    accounts::reconnect(self, server).await
  }

  pub async fn try_account(&self, account: NewAccount) -> Result<Trying, Refusal> {
    accounts::try_account(self, account).await
  }
}

pub struct Trying {
  known: Known,
  account: String,
  is_kept: bool,
}

impl Trying {
  pub fn account(&self) -> &str {
    &self.account
  }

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

#[derive(Clone)]
pub struct OpenChat(Arc<OpenParts>);

pub struct OpenParts {
  /// The window's own. It stays the same when a new chat begins and gets its `number`.
  pub identity: u64,
  pub number: Signal<Option<ChatId>>,
  pub project: Signal<Option<String>>,

  pub listed: Signal<Option<Arc<Shown>>>,
  pub opening: Signal<Opening>,
  pub lines: Signal<Arc<[Arc<Line>]>>,
  pub work: Signal<Option<Arc<AtWork>>>,
  pub held: Signal<Option<Holds>>,
  pub thinking: Signal<Option<crate::story::Thinking>>,
  pub asked: Signal<Arc<[Arc<Asked>]>>,
  pub decided: Signal<Option<Arc<Decided>>>,
  pub turn: Signal<Option<Turn>>,
  pub helpers: Signal<Arc<[Arc<Helper>]>>,
  pub tasks: Signal<Arc<[Arc<Task>]>>,
  /// The connection whose runner has told `tasks` and still tells what changes. Another one can have given their numbers to others.
  pub tasks_told_in: Signal<Option<u64>>,
  pub files: Signal<Arc<[Arc<Edited>]>>,
  pub context: Signal<Arc<[Context]>>,
  pub answers: Signal<Option<Arc<Begun>>>,
  pub takes_messages: Signal<bool>,
  pub goal: Signal<Option<Arc<Goal>>>,
  pub suggestion: Signal<Option<Suggestion>>,
  pub waiting: Signal<Arc<[Arc<Waiting>]>>,
  pub mail: Signal<Arc<[Arc<Queued>]>>,
  pub planned: Signal<Arc<[Arc<Planned>]>>,
  /// Whether an agent has one of these can stay unsure until its turn ends.
  pub asked_back: Signal<Arc<BTreeSet<u64>>>,
  /// Until an agent reads them or somebody takes them out again. The news of the chat can tell of them later than the runner answers.
  pub given_back: Signal<Arc<BTreeMap<u64, GivenBack>>>,
  /// `None` as long as the runner has not said it.
  pub surroundings: Signal<Option<Arc<Surroundings>>>,

  /// It goes up when the runner tells of the chat and nothing in its row is other: then it is something that belongs to the chat,
  /// such as a worktree.
  pub told_anew: Signal<u64>,
  pub folder_of_worktree: Signal<Option<String>>,
  /// `None` as well if it was being made before this window has heard of the chat.
  pub worktree_is_made_since: Signal<Option<u64>>,
  /// `helpers` changes with each word that one of them writes, and this hardly ever.
  pub who_helps: Signal<Arc<[WhoHelps]>>,

  /// Both are `None` until the person chooses: what the next message goes with, `goes_with` and `mode` say.
  pub chosen: Signal<Option<With>>,
  pub chosen_mode: Signal<Option<Mode>>,
  /// It counts only until the chat has begun: `switches`.
  pub chosen_servers: Signal<Switches>,
  /// `None` as well until the person chooses, and then `begins_in_worktree` says where it begins.
  pub in_worktree: Signal<Option<bool>>,
  /// What stands in the box is `in_box`: while a message is edited, this is what stood there before.
  pub draft: Draft,
  pub editing: Signal<Option<Arc<Editing>>>,
  pub caret: Signal<Option<usize>>,
  pub sending: Signal<bool>,
  /// It goes up with each message, and each edit of one, that the runner has taken.
  pub taken: Signal<u64>,
  pub refused: Signal<Option<NotDone>>,

  known: Weak<Inner>,
  kept_open: Arc<()>,
  keeping: Mutex<chats::Keeping>,
  own: Mutex<HashMap<(TypeId, Key), Box<dyn Any + Send + Sync>>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opening {
  Reading,
  There,
  Lost { why: Told },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotDone {
  pub refusal: Refusal,
  pub of_another: Option<Arc<Shown>>,
  pub choosing: Option<Choosing>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choosing {
  Folder,
  Agent,
  Mode,
  Server,
}

impl From<Refusal> for NotDone {
  fn from(refusal: Refusal) -> Self {
    Self {
      refusal,
      of_another: None,
      choosing: None,
    }
  }
}

#[derive(Clone)]
pub struct Draft {
  pub text: Signal<String>,
  pub pictures: Signal<Arc<[Attached]>>,
  pub picked: Signal<Option<Command>>,
  pub left_at: Signal<Option<usize>>,
}

impl PartialEq for Draft {
  fn eq(&self, other: &Self) -> bool {
    self.text.id() == other.text.id()
  }
}

impl Draft {
  pub fn new(text: String, pictures: Arc<[Attached]>) -> Self {
    Self {
      text: Signal::new(text),
      pictures: Signal::new(pictures),
      picked: Signal::new(None),
      left_at: Signal::new(None),
    }
  }

  pub fn of(message: Message) -> Self {
    // The box tells its pictures apart by their bytes, and the same one can be in a message twice.
    let pictures = message.images.into_iter().map(|Image { media_type, bytes }| {
      let bytes = Arc::from(&*bytes);
      Attached::from(Image { media_type, bytes })
    });
    let draft = Self::new(message.text, pictures.collect());
    draft.picked.set(message.command);
    draft
  }

  pub fn becomes(&self, other: &Self) {
    set(&self.text, other.text.get_untracked());
    set(&self.pictures, other.pictures.get_untracked());
    set(&self.picked, other.picked.get_untracked());
  }

  pub fn is_emptied(&self) {
    set(&self.text, String::new());
    set(&self.pictures, Arc::default());
    set(&self.picked, None);
  }

  pub fn is_empty(&self) -> bool {
    self.text.with_untracked(String::is_empty) && self.pictures.with_untracked(|pictures| pictures.is_empty())
  }

  /// A message can come twice: as somebody was editing it, and from the runner. What is there already is not added again.
  pub fn begins_with(&self, text: &str, pictures: &[Attached]) {
    let is_there = self.text.with_untracked(|behind| {
      let rest = behind.strip_prefix(text.trim_end());
      rest.is_some_and(|rest| rest.trim().is_empty() || rest.starts_with("\n\n"))
    });
    if !text.trim().is_empty() && !is_there {
      set(&self.picked, None);
      self.text.update(|behind| {
        *behind = match behind.trim().is_empty() {
          true => text.to_owned(),
          false => format!("{}\n\n{behind}", text.trim_end()),
        };
      });
    }
    if !pictures.is_empty() {
      self.pictures.update(|behind| {
        let is_new = |picture: &&Attached| behind.iter().all(|there| there.image != picture.image);
        *behind = pictures.iter().filter(is_new).chain(&**behind).cloned().collect();
      });
    }
  }

  pub fn begins_with_message(&self, message: Message) {
    let pictures: Vec<Attached> = message.images.into_iter().map(Attached::from).collect();
    self.begins_with(&message.text, &pictures);
    self.begins_with_command(message.command);
  }

  /// Once its text is there.
  pub fn begins_with_command(&self, command: Option<Command>) {
    let is_written = |command: &Command| self.text.with_untracked(|text| command.words(text).is_some());
    if let Some(command) = command.filter(is_written) {
      set(&self.picked, Some(command));
    }
  }
}

pub struct Editing {
  pub what: Edits,
  pub draft: Draft,
  pub stood_there_before: Option<Arc<Editing>>,
}

#[derive(Clone, PartialEq)]
pub struct InQueue {
  pub row: Arc<Waiting>,
  pub before: BTreeSet<u64>,
}

#[derive(Clone, PartialEq)]
pub struct GivenBack {
  pub place: InQueue,
  pub is_answered: bool,
}

pub enum TookOut {
  Here(Box<TakenOut>),
  AgentHasIt,
  Gone,
}

pub enum Edits {
  Earlier {
    entry: u64,
  },
  Waiting {
    row: Arc<Waiting>,
    before: BTreeSet<u64>,
    /// Nobody else has it any more.
    taken: Box<TakenOut>,
    chosen_before: Option<With>,
  },
  Sent {
    place: PlaceAmongSent,
    kept: Signal<Kept>,
  },
  /// The runner keeps it as it was, and holds it back meanwhile.
  Planned {
    number: u64,
    held: Signal<Held>,
    chosen_before: Option<With>,
  },
}

impl Editing {
  pub fn earlier(&self) -> Option<u64> {
    match self.what {
      Edits::Earlier { entry } => Some(entry),
      Edits::Waiting { .. } | Edits::Sent { .. } | Edits::Planned { .. } => None,
    }
  }

  pub fn planned(&self) -> Option<u64> {
    match self.what {
      Edits::Planned { number, .. } => Some(number),
      Edits::Earlier { .. } | Edits::Waiting { .. } | Edits::Sent { .. } => None,
    }
  }

  pub fn awaits_the_runner(&self) -> bool {
    match &self.what {
      Edits::Planned { held, .. } => held.with(|held| !matches!(held.is, Is::There { .. })),
      Edits::Earlier { .. } | Edits::Waiting { .. } | Edits::Sent { .. } => false,
    }
  }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Attached {
  pub image: Image,
  /// `None` if it was pasted, or comes from a message.
  pub name: Option<String>,
}

impl From<Image> for Attached {
  fn from(image: Image) -> Self {
    Self { image, name: None }
  }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fold {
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

impl PartialEq for OpenChat {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhoHelps {
  pub by: simpleharness_link::chat::Begun,
  pub number: u32,
  pub name: Arc<str>,
  pub worktree: Option<WorktreeId>,
}

impl WhoHelps {
  fn of(helper: &Arc<Helper>) -> Self {
    Self {
      number: helper.number,
      by: helper.by.clone(),
      name: helper.name.as_str().into(),
      worktree: helper.worktree,
    }
  }
}

impl OpenChat {
  pub(crate) fn here(&self) -> ChatHere {
    ChatHere {
      identity: self.identity,
      number: self.number.get_untracked(),
    }
  }

  fn new(known: Weak<Inner>, number: Option<ChatId>) -> Self {
    let opening = match number {
      Some(_) => Opening::Reading,
      None => Opening::There,
    };
    Self(Arc::new(OpenParts {
      identity: chats::next_identity(),
      number: Signal::new(number),
      told_anew: Signal::new(0),
      folder_of_worktree: Signal::new(None),
      worktree_is_made_since: Signal::new(None),
      who_helps: Signal::new(Arc::default()),
      project: Signal::new(None),
      listed: Signal::new(None),
      opening: Signal::new(opening),
      lines: Signal::new(Arc::default()),
      work: Signal::new(None),
      held: Signal::new(None),
      thinking: Signal::new(None),
      asked: Signal::new(Arc::default()),
      decided: Signal::new(None),
      turn: Signal::new(None),
      helpers: Signal::new(Arc::default()),
      tasks: Signal::new(Arc::default()),
      tasks_told_in: Signal::new(None),
      files: Signal::new(Arc::default()),
      context: Signal::new(Arc::default()),
      answers: Signal::new(None),
      takes_messages: Signal::new(false),
      goal: Signal::new(None),
      suggestion: Signal::new(None),
      waiting: Signal::new(Arc::default()),
      mail: Signal::new(Arc::default()),
      planned: Signal::new(Arc::default()),
      asked_back: Signal::new(Arc::default()),
      given_back: Signal::new(Arc::default()),
      surroundings: Signal::new(None),
      chosen: Signal::new(None),
      chosen_mode: Signal::new(None),
      chosen_servers: Signal::new(Switches::new()),
      in_worktree: Signal::new(None),
      draft: Draft::new(String::new(), Arc::default()),
      editing: Signal::new(None),
      caret: Signal::new(None),
      sending: Signal::new(false),
      taken: Signal::new(0),
      refused: Signal::new(None),
      known,
      kept_open: Arc::default(),
      keeping: Mutex::default(),
      own: Mutex::default(),
    }))
  }

  pub fn in_box(&self) -> Draft {
    self.editing.with(|editing| self.draft_with(editing.as_deref()))
  }

  pub fn in_box_untracked(&self) -> Draft {
    self
      .editing
      .with_untracked(|editing| self.draft_with(editing.as_deref()))
  }

  fn draft_with(&self, editing: Option<&Editing>) -> Draft {
    editing.map_or(&self.draft, |editing| &editing.draft).clone()
  }

  pub fn worktree(&self) -> Option<Worktree> {
    self
      .listed
      .with(|listed| listed.as_ref()?.chat.worktree.as_deref().cloned())
  }

  pub fn works_in(&self) -> Option<String> {
    let (own, project) = (self.folder_of_worktree.get(), self.project.get());
    own.or(project)
  }

  pub fn works_in_untracked(&self) -> Option<String> {
    let own = self.folder_of_worktree.get_untracked();
    own.or_else(|| self.project.get_untracked())
  }

  fn is_listed(&self, listed: Option<Arc<Shown>>) {
    let worktree = listed.as_ref().and_then(|listed| listed.chat.worktree.as_ref());
    let folder = worktree.map(|worktree| worktree.folder.clone());
    set(&self.folder_of_worktree, folder.filter(|folder| !folder.is_empty()));
    let makes = |listed: &Option<Arc<Shown>>| listed.as_ref().is_some_and(|listed| makes_worktree(&listed.chat));
    if makes(&listed) && !self.listed.with_untracked(makes) {
      let has_seen_it_begin = self.sending.get_untracked() || self.listed.with_untracked(Option::is_some);
      let known = self.known.upgrade().filter(|_| has_seen_it_begin);
      set(&self.worktree_is_made_since, known.map(|known| known.clock.now()));
    }
    set(&self.listed, listed);
  }

  pub fn is_shown(&self) -> bool {
    let known = self.known.upgrade();
    known.is_some_and(|known| known.shown.with_untracked(|shown| shown == self))
  }

  pub fn is_at_work(&self) -> bool {
    let works = |listed: &Arc<Shown>| listed.chat.now != Now::Idle;
    self.listed.with_untracked(|listed| listed.as_ref().is_some_and(works))
  }

  /// Nobody else has what was taken out of its row if this window breaks off.
  fn written(&self) -> String {
    let all = Draft::new(self.draft.text.get_untracked(), Arc::default());
    let editing = successors(self.editing.get_untracked(), |editing| {
      editing.stood_there_before.clone()
    });
    for editing in editing.filter(|editing| matches!(editing.what, Edits::Waiting { .. })) {
      all.begins_with(&editing.draft.text.get_untracked(), &[]);
    }
    all.text.get_untracked()
  }

  pub fn changes_what_waits(&self) -> bool {
    let waits = |editing: &Arc<Editing>| editing.earlier().is_none();
    self
      .editing
      .with_untracked(|editing| editing.as_ref().is_some_and(waits))
  }

  pub fn stops_editing(&self) -> Option<Arc<Editing>> {
    let editing = self.editing.get_untracked()?;
    self.chooses_as_before(&editing);
    self.editing.set(editing.stood_there_before.clone());
    Some(editing)
  }

  pub fn chooses_as_before(&self, editing: &Editing) {
    if let Edits::Waiting { chosen_before, .. } | Edits::Planned { chosen_before, .. } = &editing.what {
      set(&self.chosen, chosen_before.clone());
    }
  }

  pub fn line(&self, key: Key) -> Option<Arc<Line>> {
    self
      .lines
      .with_untracked(|lines| lines.iter().find(|line| line.key == key).cloned())
  }

  fn goes_on_with(&self) -> Option<With> {
    let first = || {
      self.waiting.with(|waiting| {
        let mut rows = waiting.iter();
        let row = rows.find(|row| row.was_for.is_none() && row.script.is_none())?;
        Some(as_begun(&row.by))
      })
    };
    self.answers.get().as_deref().map(as_begun).or_else(first)
  }

  /// A message steers only a turn that began with the very same. So where that turn has named no model, this names none either,
  /// though `goes_with` shows the agent's default by its name. A choice without a model means the one that is set for the account.
  pub fn sends_with(&self) -> Option<With> {
    let known = Known(self.known.upgrade()?);
    let settings = known.0.settings.get();
    let with = self.goes_with()?;
    let begins = settings.beginning(&self.project.get().unwrap_or_default());
    // Whoever was sent to last without a model had the agent's default, whatever has been set for the account since.
    let had_the_default = self.chosen.get().as_ref() != Some(&with) && begins.last == Some(&with);
    let whole = known.with_default(match had_the_default {
      true => with.clone(),
      false => as_begun(&with.begun(&settings)?),
    });
    let is_same = |last: &With| *last == with || known.with_default(last.clone()) == whole;
    Some(self.goes_on_with().filter(is_same).unwrap_or(whole))
  }

  pub fn goes_with(&self) -> Option<With> {
    let known = Known(self.known.upgrade()?);
    let settings = known.0.settings.get();
    let is_there = |with: &With| settings.account(&with.account).is_some();
    let last = self.goes_on_with().map(|last| known.with_default(last));
    let chosen = self.chosen.get().filter(is_there).or(last.filter(is_there));
    chosen.or_else(|| {
      let project = self.project.get().unwrap_or_default();
      let beginning = settings.beginning(&project);
      let account = beginning.account?;
      if let Some(last) = beginning.last {
        let mut last = last.clone();
        if let Said::Is(models) = known.models(&account.id).get() {
          if lacks(&models, &last) {
            return Some(begins_with(account));
          }
          last.model = last.model.or_else(|| models.first().map(|model| model.id.clone()));
        }
        return Some(last);
      }
      Some(begins_with(account))
    })
  }

  /// Until the chat has been read, `goes_with` names the account that its project begins with, whoever has answered last.
  pub fn is_known_who_answers(&self) -> bool {
    let is_there = self.opening.get() == Opening::There;
    let (is_chosen, has_answered) = (self.chosen.with(Option::is_some), self.answers.with(Option::is_some));
    is_there || is_chosen || has_answered
  }

  pub fn switches(&self) -> Switches {
    let (listed, chosen) = (self.listed.get(), self.chosen_servers.get());
    listed.map_or(chosen, |listed| listed.chat.servers.clone())
  }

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

  pub fn chose(&self, choosing: Choosing, taken: Result<(), Refusal>) {
    match taken {
      Err(refusal) => self.refused.set(Some(NotDone {
        choosing: Some(choosing),
        ..refusal.into()
      })),
      Ok(()) => {
        let is_of_it = |refused: &NotDone| refused.choosing == Some(choosing);
        if self
          .refused
          .with_untracked(|refused| refused.as_ref().is_some_and(is_of_it))
        {
          self.refused.set(None);
        }
      }
    }
  }

  pub fn send(&self) {
    chats::send(self);
  }

  pub fn waits(&self, when: Option<When>, steer: bool) -> bool {
    chats::waits(self, when, steer)
  }

  pub fn goes_later(&self) -> bool {
    let is_planned = |editing: &Arc<Editing>| editing.planned().is_some();
    let changes_a_planned = |editing: &Option<Arc<Editing>>| editing.as_ref().is_some_and(is_planned);
    lock(&self.keeping).goes_at.is_some() || self.editing.with_untracked(changes_a_planned)
  }

  pub fn planned_in_box(&self) -> Vec<u64> {
    let editing = successors(self.editing.get(), |editing| editing.stood_there_before.clone());
    let planned = editing.filter_map(|editing| editing.planned());
    planned.collect()
  }

  pub fn shows_what_waited(&self) {
    chats::show_what_waited(self);
  }

  pub fn waits_no_more(&self) {
    chats::waits_no_more(self);
  }

  pub fn stop(&self) {
    chats::stop(self);
  }

  pub fn take_out(&self, waiting: u64, then: impl FnOnce(Result<TookOut, Refusal>) + Send + 'static) {
    chats::take_out(self, waiting, then);
  }

  pub fn remove(&self, waiting: u64, then: impl FnOnce(Result<TookOut, Refusal>) + Send + 'static) {
    chats::remove(self, waiting, then);
  }

  pub fn let_go(&self, waiting: u64) {
    chats::let_go(self, waiting);
  }

  pub fn hold_planned(&self, planned: u64, then: impl FnOnce(Result<Option<TakenOut>, Refusal>) + Send + 'static) {
    chats::hold_planned(self, planned, then);
  }

  pub fn let_go_planned(&self, planned: u64) {
    chats::let_go_planned(self, planned);
  }

  pub fn put_back(&self, row: InQueue, taken: TakenOut) {
    chats::put_back(self, row, taken);
  }

  pub fn put_back_changed(&self, row: InQueue, changed: TakenOut, as_it_was: TakenOut) {
    chats::put_back_changed(self, row, changed, as_it_was);
  }

  pub fn send_now(&self, waiting: u64) {
    chats::send_now(self, waiting);
  }

  pub fn send_first(&self) {
    chats::send_first(self);
  }

  /// `then` may hold nothing of the window, which can close before the answer comes.
  pub fn tell_now(&self, untold: u64, with: Option<With>, then: impl FnOnce() + Send + 'static) {
    chats::tell_now(self, untold, with, then);
  }

  #[must_use]
  pub fn keep_open(&self) -> Arc<()> {
    self.kept_open.clone()
  }

  fn is_kept_open(&self) -> bool {
    Arc::strong_count(&self.kept_open) > 1
  }

  pub fn try_again(&self) {
    chats::try_again(self);
  }

  pub(crate) async fn begin_unsaid(&self) -> Result<ChatId, Refusal> {
    chats::begin_unsaid(self).await
  }

  pub fn change_goal(&self, does: OfGoal) {
    chats::change_goal(self, does);
  }

  pub fn compact(&self, keep: &str, with: With) {
    chats::compact(self, keep, with);
  }

  fn read_messages(&self, entered: &[(u64, u64)]) {
    let is_known = |all: &Arc<BTreeMap<u64, GivenBack>>| entered.iter().any(|(waiting, _)| all.contains_key(waiting));
    if self.given_back.with_untracked(is_known) {
      self.given_back.update(|all| {
        let all = Arc::make_mut(all);
        entered.iter().for_each(|(waiting, _)| _ = all.remove(waiting));
      });
    }
    let mut own = lock(&self.own);
    let fold = TypeId::of::<Fold>();
    for &(waiting, entry) in entered {
      if let Some(state) = own.remove(&(fold, Key::Unread(waiting))) {
        own.insert((fold, Key::Entry(entry)), state);
      }
    }
  }

  pub fn fold(&self, line: Key) -> Signal<Fold> {
    self.own(line)
  }

  /// Found again by its type and by `of`: two parts that keep a `bool` for the same `Key` would share it.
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

#[derive(Clone)]
pub struct Remembered {
  pub is_read: Signal<bool>,
  /// Before that the window stands where the system has put it, and `window` is not to be written.
  pub is_placed: Signal<bool>,
  pub window: Signal<Option<WindowPlace>>,
  pub seen: Signal<Arc<Seen>>,
  pub folded: Signal<Arc<BTreeSet<String>>>,
  pub used: Signal<Arc<[With]>>,
  pub files_of_skills_used: Signal<Arc<[String]>>,
  pub typed: Signal<Arc<BTreeMap<String, Vec<String>>>>,
}

impl Default for Remembered {
  fn default() -> Self {
    Self {
      is_read: Signal::new(false),
      is_placed: Signal::new(false),
      window: Signal::new(None),
      seen: Signal::new(Arc::default()),
      folded: Signal::new(Arc::default()),
      used: Signal::new(Arc::default()),
      files_of_skills_used: Signal::new(Arc::default()),
      typed: Signal::new(Arc::default()),
    }
  }
}

/// In physical pixels, whatever the screen is scaled by.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowPlace {
  pub x: i32,
  pub y: i32,
  pub width: u32,
  pub height: u32,
  pub is_maximized: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Seen {
  pub all_before: u64,
  pub chats: BTreeMap<ChatId, u64>,
  pub missed: BTreeMap<ChatId, u64>,
}

impl Seen {
  pub fn knows(&self, chat: &Listed) -> bool {
    let seen = self.chats.get(&chat.id).copied().unwrap_or_default();
    chat.changed <= seen.max(self.all_before)
  }

  pub fn knows_what_was_missed(&self, chat: &Listed) -> bool {
    chat.missed.is_none() || self.missed.get(&chat.id).copied() >= chat.missed
  }
}

pub(crate) fn lock<T>(what: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
  what.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
