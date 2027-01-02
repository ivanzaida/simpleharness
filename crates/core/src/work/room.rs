use std::collections::HashSet;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, PoisonError, RwLock, Weak};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, join, join_all};
use serde_json::Value;
use simpleharness_link::approval::Mode;
use simpleharness_link::changes::Returning;
use simpleharness_link::chat::{Begun, ChatId, MOST_PICTURES, Message, Reply};
use simpleharness_link::commands::Command;
use simpleharness_link::install::{Install, Installed};
use simpleharness_link::messages::{Refusal, With};
use simpleharness_link::question::{PlanReply, Who};
use simpleharness_link::told;
use simpleharness_link::wire::{LONGEST, LONGEST_MESSAGE};
use tokio::sync::{Mutex, MutexGuard};
use tokio::task::spawn_blocking;
use tokio::time::{sleep, timeout};
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

use crate::agent::{self, Agent};
use crate::browser::Browser;
use crate::clock::Clock;
use crate::commands::{Commands, OfProject, SoFar};
use crate::conversation::{Answerer, Around, Chat, ChatError, Chats, Cover, Forgotten, size};
use crate::event::{Failure, FailureKind};
use crate::helpers::{Helpers, Past};
use crate::hidden::MARK;
use crate::mcp::Servers;
use crate::scripts::trust::Trust;
use crate::settings::{Settings, SettingsError, SettingsStore};
use crate::tasks::{Outputs, Tasks};
use crate::tools::chat_history::ChatHistory;
use crate::tools::chats::{HoldFile, ListChats, Others, StartChat};
use crate::tools::computer::Computer;
use crate::tools::delegate::Delegate;
use crate::tools::helpers::ListHelpers;
use crate::tools::path::OwnData;
use crate::tools::present_plan::PresentPlan;
use crate::tools::schedule::Schedule;
use crate::tools::send_message::SendMessage;
use crate::tools::tool::{Shelf, Tool};
use crate::tools::web_search::WebSearch;
use crate::tools::worktree::{AddWorktree, DeleteWorktree, OwnWorktrees};
use crate::tools::{Door, ToolDefinition, Toolbox};
use crate::work::installing;
use crate::work::limits::Limits;
use crate::work::pages::Pages;
use crate::work::project::Lists;
use crate::work::usage::Usage;
use crate::worktrees::Worktrees;
use kit::Kit;
use others::OfRoom;
use refusal::{fault, of_chat, of_settings, refused};
use worktrees::MadeHere;

mod goal;
pub(super) mod kit;
mod others;
mod pictures;
pub(super) mod refusal;
mod scripts;
mod suggesting;
mod system;
mod terminal;
mod waking;
mod worktrees;
#[cfg(feature = "testing")]
pub use waking::Gathering;

const LONGEST_LAST: Duration = Duration::from_secs(5);
/// An agent that does not say so soon whether it can be used is asked with the message itself.
const LONGEST_STANDING: Duration = Duration::from_secs(10);

pub trait Agents: Send + Sync + 'static {
  fn claude_logins<'a>(&self, _data: &'a std::path::Path) -> BoxFuture<'a, Vec<agent::LoginMethod>> {
    Box::pin(async { Vec::new() })
  }

  fn installs(&self, _install: Install, _data: PathBuf) -> BoxFuture<'static, Result<Installed, Refusal>> {
    Box::pin(async { Err(refused(told!("install.not_here"))) })
  }

  fn agent<'a>(
    &'a self,
    settings: &'a SettingsStore,
    account: &'a str,
    browser: agent::Browser,
  ) -> BoxFuture<'a, Result<Arc<dyn Agent>, SettingsError>>;
}

pub struct OfSettings;

impl Agents for OfSettings {
  fn claude_logins<'a>(&self, data: &'a std::path::Path) -> BoxFuture<'a, Vec<agent::LoginMethod>> {
    Box::pin(async move { agent::ClaudeCode::new(None, data).methods().await })
  }

  fn installs(&self, install: Install, data: PathBuf) -> BoxFuture<'static, Result<Installed, Refusal>> {
    Box::pin(async move { installing::on_this_computer(install, &data).await })
  }

  fn agent<'a>(
    &'a self,
    settings: &'a SettingsStore,
    account: &'a str,
    browser: agent::Browser,
  ) -> BoxFuture<'a, Result<Arc<dyn Agent>, SettingsError>> {
    Box::pin(settings.agent(account, browser))
  }
}

pub struct Parts {
  pub chats: Arc<Chats>,
  pub settings: Arc<SettingsStore>,
  pub agents: Arc<dyn Agents>,
  pub limits: Arc<Limits>,
  pub usage: Arc<Usage>,
  pub servers: Arc<Servers>,
  pub browser: Arc<Browser>,
  pub pages: Arc<Pages>,
  /// One for all rooms, for its searches wait for each other.
  pub search: Arc<WebSearch>,
  pub data: OwnData,
  pub logs: PathBuf,
  pub worktrees: Arc<Worktrees>,
  pub home: Option<PathBuf>,
  pub outputs: Outputs,
  pub lists: Lists,
  pub models: crate::helpers::models::Lists,
  pub trust: Arc<Trust>,
  pub clock: Arc<dyn Clock>,
  /// Set once they are there, for they need these.
  pub rooms: std::sync::OnceLock<Weak<super::rooms::Rooms>>,
  pub computer: Arc<Computer>,
}

const BEFORE_SERVERS_ARE_TOLD_AGAIN: Duration = Duration::from_secs(1);

impl Parts {
  /// Has to be called whenever the servers in the settings have changed, or what is switched in a chat.
  pub(super) async fn tell_servers(self: &Arc<Self>) -> Result<(), ChatError> {
    // One after the other, and each with what is set by then. So the last one brings the newest.
    let mut again = self.servers.telling().await;
    let switched = match self.chats.switched().await {
      Ok(switched) => switched,
      Err(error) => {
        self.servers.offer_nothing();
        again.get_or_insert_with(|| AbortOnDropHandle::new(tokio::spawn(tell_servers_again(Arc::downgrade(self)))));
        return Err(error);
      }
    };
    let changed = self.servers.switch(self.settings.now().servers.clone(), switched);
    changed.into_iter().for_each(|chat| self.chats.mark(chat));
    // It can be the one that has come here, so nothing may wait after this.
    *again = None;
    Ok(())
  }

  pub(super) async fn agent(&self, account: &str, browser: agent::Browser) -> Result<Arc<dyn Agent>, SettingsError> {
    let agent = self.agents.agent(&self.settings, account, browser).await?;
    Ok(self.limits.watched(account, self.usage.watched(account, agent)))
  }
}

fn tell_servers_again(parts: Weak<Parts>) -> BoxFuture<'static, ()> {
  Box::pin(async move {
    loop {
      sleep(BEFORE_SERVERS_ARE_TOLD_AGAIN).await;
      let Some(parts) = parts.upgrade() else { break };
      if parts.tell_servers().await.is_ok() {
        break;
      }
    }
  })
}

#[derive(Clone, Copy)]
pub enum Which {
  Waiting(u64),
  First,
}

impl Which {
  /// Whether a turn has to begin for it, and `None` if there is no first one.
  pub fn send(self, chat: &Chat) -> Result<Option<bool>, ChatError> {
    match self {
      Self::Waiting(number) => chat.send_now(number).map(Some),
      Self::First => chat.send_first(),
    }
  }
}

/// Dropping it ends everything that runs, the commands in the background as well. With it goes what the person has
/// allowed for the rest of the chat, and which files its agents have read.
pub struct Room {
  chat: Arc<Chat>,
  pub(super) kit: Arc<Kit>,
  helpers: Arc<Helpers>,
  /// Nothing on its shelves may hold the helpers, nor they it: neither would ever go.
  door: Arc<Door>,
  not_for_helpers: Arc<NotForHelpers>,
  /// Held while a turn is made ready, until the chat has it.
  beginning: Mutex<()>,
  mode: Arc<Mutex<()>>,
  scripts: scripts::Runs,
  at_check: Mutex<Option<goal::AtCheck>>,
  me: Weak<Self>,
  #[cfg(feature = "testing")]
  gathering: std::sync::OnceLock<Arc<Gathering>>,
}

struct NotForHelpers {
  chat_history: Arc<dyn Tool>,
  present_plan: Arc<dyn Tool>,
  schedule: Arc<dyn Tool>,
  others: Arc<dyn Others>,
  with_others: Vec<Arc<dyn Tool>>,
  for_turn: RwLock<ForTurn>,
}

#[derive(Default)]
struct ForTurn {
  send_message: Option<Arc<dyn Tool>>,
  others: Vec<Arc<dyn Tool>>,
}

impl Shelf for NotForHelpers {
  fn tools(&self) -> Vec<Arc<dyn Tool>> {
    let for_turn = self.for_turn.read().unwrap_or_else(PoisonError::into_inner);
    let mut tools = vec![
      self.present_plan.clone(),
      self.schedule.clone(),
      self.chat_history.clone(),
    ];
    tools.extend(for_turn.send_message.clone());
    tools.extend(self.with_others.iter().cloned());
    tools.extend(for_turn.others.iter().cloned());
    tools
  }
}

struct AroundChat {
  door: Arc<Door>,
  tasks: Tasks,
  history: Arc<ChatHistory>,
}

impl Around for AroundChat {
  fn tasks(&self) -> Vec<(u32, String)> {
    let list = self.tasks.watch();
    let all = list.borrow();
    // What the person has typed in their terminal goes to a model only when it asks for it.
    let running = all
      .iter()
      .filter(|task| task.background && !task.from_terminal && !task.state.is_over());
    running.map(|task| (task.id, task.command.clone())).collect()
  }

  fn cover(&self) -> BoxFuture<'_, Result<Cover, String>> {
    Box::pin(self.history.cover())
  }

  fn count_of_hidden(&self) -> Option<u64> {
    self.history.count_of_hidden()
  }

  fn hide(&self, given: &mut Value) {
    self.history.hidden().json(given);
  }

  fn forget_what_was_read(&self) {
    self.door.forget_what_was_read();
  }
}

impl Room {
  /// From here on the mode is changed only with [`Room::set_mode`], for the tools have their own copy of it.
  pub async fn open(parts: Arc<Parts>, chat: ChatId, given_up: &CancellationToken) -> Result<Arc<Self>, Refusal> {
    let listed = parts.chats.listed(chat).await.map_err(of_chat)?;
    let chat = parts.chats.chat(chat).await.map_err(of_chat)?;
    let clock = parts.clock.clone();
    let (answering, in_turn) = (Arc::downgrade(&chat), Arc::downgrade(&chat));
    let works = move || {
      answering
        .upgrade()
        .is_some_and(|chat| chat.is_answering() || chat.has_helpers_at_work())
    };
    let turn_of = move |who: &Who| in_turn.upgrade()?.turn_of(who);
    let kit = Kit::open(parts, listed, &chat, works, turn_of).await?;
    kit.keep_folders();
    // A turn that the room before this one has left may still be writing down its end, and so may its helper.
    chat.stop_turn().await;
    chat.all_saved().await;
    kit
      .desk
      .knows_covered_names(chat.names_with_mark().await.map_err(of_chat)?);
    kit.covers.renew().await;
    chat.hides(kit.covers.clone());
    // Somebody may have changed the mode in there at the last moment.
    let mode = kit.chats().mode(chat.id()).await.map_err(of_chat)?;
    kit.desk.approval().set_mode(mode);
    let mut past = chat.past_helpers(Past::hear).await.map_err(of_chat)?;
    kit
      .name_helpers(&kit.settings(), std::mem::take(&mut past.labels))
      .await?;
    kit.tasks.notify_on_end(chat.changes().refresh);
    kit.tasks.tell(chat.bell());
    tokio::spawn(goal::hears_of_commands(Arc::downgrade(&chat), kit.tasks.watch()));
    chat.when_told(kit.tasks.when_told());
    kit.desk.hears_steering(chat.steered());
    let helpers = Helpers::new(kit.desk.clone(), kit.clone(), chat.helped(), past);
    let helpers = Arc::new(helpers.with_mail(chat.mail_of_helpers()));
    let cut_off = chat.cut_off_helpers().into_iter();
    let looked_at = join_all(cut_off.map(|helper| kit.looks_at_what_was_cut_off(helper, given_up))).await;
    looked_at.into_iter().for_each(|helper| chat.has_looked_at(helper));
    let others: Arc<dyn Others> = Arc::new(OfRoom::new(kit.parts().clone(), &chat, &kit));
    let worktrees: Arc<dyn OwnWorktrees> = Arc::new(MadeHere(kit.clone()));
    let not_for_helpers = Arc::new(NotForHelpers {
      chat_history: kit.chat_history.clone(),
      present_plan: Arc::new(PresentPlan::new(chat.questions(), kit.desk.clone())),
      schedule: Arc::new(Schedule::new(chat.plans(), kit.chat_history.clone(), clock)),
      with_others: vec![
        Arc::new(ListChats(others.clone())),
        Arc::new(StartChat(others.clone())),
        Arc::new(HoldFile(others.clone())),
        Arc::new(AddWorktree(worktrees.clone())),
        Arc::new(DeleteWorktree(worktrees)),
      ],
      others,
      for_turn: RwLock::default(),
    });
    let room = Arc::new_cyclic(|me| Self {
      chat,
      helpers,
      door: Arc::new(Door::new(kit.desk.clone(), kit.shelves(not_for_helpers.clone()))),
      not_for_helpers,
      beginning: Mutex::default(),
      mode: Arc::default(),
      scripts: scripts::Runs::default(),
      at_check: Mutex::default(),
      me: me.clone(),
      #[cfg(feature = "testing")]
      gathering: std::sync::OnceLock::new(),
      kit,
    });
    room.kit.scripts.connect(room.me.clone());
    Ok(room)
  }

  #[cfg(feature = "testing")]
  pub fn gathers_through(&self, gathering: Arc<Gathering>) {
    let _ = self.gathering.set(gathering);
  }

  pub fn chat(&self) -> &Arc<Chat> {
    &self.chat
  }

  /// Whoever waits for what a command prints takes a copy of this and not the room, which would stay for that long.
  pub fn tasks(&self) -> &Tasks {
    &self.kit.tasks
  }

  pub fn helpers(&self) -> &Arc<Helpers> {
    &self.helpers
  }

  /// An error means that the message was not taken. If only saving it fails, it is in the chat, and its turn fails.
  pub async fn say(
    &self,
    message: Message,
    with: &With,
    place: Option<u64>,
    given_up: &CancellationToken,
  ) -> Result<(), Refusal> {
    self.say_at(message, with, place, false, None, given_up).await
  }

  pub(super) async fn say_at(
    &self,
    mut message: Message,
    with: &With,
    place: Option<u64>,
    steer: bool,
    thinking_since: Option<u64>,
    given_up: &CancellationToken,
  ) -> Result<(), Refusal> {
    // No agent gets it, so it waits for none.
    if let Some(Command::Script { name, file }) = message.command.clone() {
      can_be_given(&message)?;
      prepare_message(&mut message, given_up).await?;
      self.runs(name, file, message, with).await?;
      place.iter().for_each(|place| self.chat.let_go(*place, None));
      return Ok(());
    }
    let one_at_a_time = self.beginning.lock().await;
    prepare_message(&mut message, given_up).await?;
    self.can_be_used(&message).await?;
    loop {
      let mut begun = begun(&self.kit.settings(), with)?;
      // Without anything that the agent which works would notice.
      if self.chat.is_answering()
        && self
          .chat
          .wait_for_turn(message.clone(), begun.clone(), place, steer)
          .await
          .map_err(of_chat)?
      {
        self.kit.sent(begun);
        return Ok(());
      }
      if place.is_some_and(|place| self.chat.is_among_others(place)) {
        let waits = self.chat.wait_first(message, begun.clone(), place).await;
        waits.map_err(of_chat)?;
        self.kit.sent(begun);
        // Why it cannot go stands at its row.
        let _ = self.begin_next(&one_at_a_time, given_up).await;
        return Ok(());
      }
      let said = match &message.command {
        Some(Command::Compact) => self.compact(&message, with, given_up).await?,
        command => {
          let by = self.answerer(with, given_up).await?;
          begun = by.begun();
          self.wants_plan_for(command).await.map_err(of_chat)?;
          self.chat.say_at(message.clone(), by, thinking_since, place).await
        }
      };
      match said {
        // Something that waits has come back meanwhile and goes first.
        Err(ChatError::Working) => {}
        said => {
          said.map_err(of_chat)?;
          self.kit.sent(begun);
          place.iter().for_each(|place| self.chat.let_go(*place, None));
          return Ok(());
        }
      }
    }
  }

  async fn compact(
    &self,
    message: &Message,
    with: &With,
    given_up: &CancellationToken,
  ) -> Result<Result<(), ChatError>, Refusal> {
    self.chat.can_compact().await.map_err(of_chat)?;
    let by = self.answerer(with, given_up).await?;
    // Nobody works on a plan now, and one that was closed without a yes holds nobody up any more.
    self.wants_plan_as_before().await.map_err(of_chat)?;
    let keep = Command::Compact.words(&message.text).unwrap_or_default();
    Ok(self.chat.compact(keep.into(), by).await)
  }

  /// Has to be told before each turn, for it holds until the yes, and after the turn too.
  fn wants_plan(&self, command: &Option<Command>) {
    self.kit.desk.approval().set_wants_plan(*command == Some(Command::Plan));
  }

  /// A goal allows nothing: a plan that is wanted before it is wanted still.
  async fn wants_plan_for(&self, command: &Option<Command>) -> Result<(), ChatError> {
    match command {
      Some(Command::Goal) => self.wants_plan_as_before().await?,
      command => self.wants_plan(command),
    }
    Ok(())
  }

  async fn wants_plan_as_before(&self) -> Result<(), ChatError> {
    let wants = self.chat.still_wants_plan().await?;
    self.kit.desk.approval().set_wants_plan(wants);
    Ok(())
  }

  /// It is refused only if its turn has to begin now and cannot. `false` if there is no first one.
  pub async fn send_now(&self, which: Which, given_up: &CancellationToken) -> Result<bool, Refusal> {
    let one_at_a_time = self.beginning.lock().await;
    let begins = which.send(&self.chat).map_err(of_chat)?;
    if begins == Some(true) {
      self.begin_next(&one_at_a_time, given_up).await?;
    }
    Ok(begins.is_some())
  }

  /// For whoever has heard of [`Chat::follows`]. An error stands in the chat already, at the message.
  pub async fn go_on(&self, given_up: &CancellationToken) -> Result<(), Refusal> {
    self.gathers(given_up).await;
    let one_at_a_time = self.beginning.lock().await;
    self.begin_next(&one_at_a_time, given_up).await?;
    self.goes_on_for_goal(given_up).await;
    Ok(())
  }

  async fn begin_next(&self, _: &MutexGuard<'_, ()>, given_up: &CancellationToken) -> Result<(), Refusal> {
    while let Some((waiting, by, message)) = self.chat.next_to_send() {
      let can_begin = match message.command {
        Some(Command::Compact) => self.chat.can_compact().await,
        _ => Ok(()),
      };
      if let Err(ChatError::CompactedAlready(_)) = can_begin {
        self.chat.drop_compact(waiting);
        continue;
      }
      let with = With {
        account: by.account,
        model: by.model,
        effort: by.effort,
      }
      .fixed();
      let ready = async {
        can_begin.map_err(of_chat)?;
        self.can_be_used(&message).await?;
        self.ready(&with, given_up).await
      };
      let ready = tokio::select! {
        biased;
        () = given_up.cancelled() => {
          self.chat.hold_back();
          return Err(refused(told!("chat.message_stopped")));
        }
        ready = ready => ready,
      };
      let sent = match ready {
        Ok(by) => match self.send(waiting, &message, by).await {
          // The end of that turn brings the next one that waits.
          Err(ChatError::Working) => return Ok(()),
          sent => sent.map_err(of_chat),
        },
        Err(refusal) => Err(refusal),
      };
      match sent {
        Ok(true) => return Ok(()),
        Err(refusal) if self.chat.cannot_go(waiting, refusal.clone()) => return Err(refusal),
        // It was taken out in the meantime.
        Ok(false) | Err(_) => {}
      }
    }
    self.wake_next(given_up).await
  }

  async fn send(&self, waiting: u64, message: &Message, by: Answerer) -> Result<bool, ChatError> {
    if message.command == Some(Command::Compact) {
      self.wants_plan_as_before().await?;
      return self.chat.send_compact(waiting, by).await;
    }
    match message.command != Some(Command::Plan) && self.chat.is_no_word_of_the_person(waiting) {
      true => self.wants_plan_as_before().await?,
      false => self.wants_plan_for(&message.command).await?,
    }
    self.chat.send(waiting, by).await
  }

  /// Once it is in the chat it can only be tried again there. So it stays where it waits if its account is of no use.
  async fn ready(&self, with: &With, given_up: &CancellationToken) -> Result<Answerer, Refusal> {
    let by = self.answerer(with, given_up).await?;
    match timeout(LONGEST_STANDING, by.agent.standing()).await {
      Ok(Err(error)) => {
        let Failure { kind, told } = Failure::from(&error);
        match kind {
          FailureKind::SignedOut | FailureKind::KeyRefused | FailureKind::NotInstalled => Err(Refusal { kind, told }),
          _ => Ok(by),
        }
      }
      Ok(Ok(_)) | Err(_) => Ok(by),
    }
  }

  pub async fn try_again(&self, with: &With, given_up: &CancellationToken) -> Result<(), Refusal> {
    let _one_at_a_time = self.begin().await?;
    let by = self.answerer(with, given_up).await?;
    self.wants_plan_as_before().await.map_err(of_chat)?;
    self.chat.try_again(by).await.map_err(of_chat)
  }

  pub async fn say_instead(
    &self,
    of: u64,
    mut message: Message,
    with: &With,
    thinking_since: Option<u64>,
    given_up: &CancellationToken,
  ) -> Result<(), Refusal> {
    let _one_at_a_time = self.begin().await?;
    self.settles().await?;
    prepare_message(&mut message, given_up).await?;
    self.can_be_used(&message).await?;
    let by = self.answerer(with, given_up).await?;
    let begun = by.begun();
    self.wants_plan_for(&message.command).await.map_err(of_chat)?;
    let is_goal = message.command == Some(Command::Goal);
    let said = self
      .chat
      .say_instead_at(of, message, by, thinking_since, self.kit.reach().await, self.forget());
    said.await.map_err(of_chat)?;
    self.kit.sent(begun);
    if is_goal {
      // What it was asked for before can have been behind the message that this one has replaced.
      self.wants_plan_as_before().await.map_err(of_chat)?;
    }
    Ok(())
  }

  pub async fn go_back(&self, before: u64, files: HashSet<String>) -> Result<(Message, Vec<Returning>), Refusal> {
    let _one_at_a_time = self.begin().await?;
    self.settles().await?;
    let went_back = self.chat.go_back(before, files, self.kit.reach().await, self.forget());
    went_back.await.map_err(of_chat)
  }

  /// What a stopped helper still says, or a call that was changing files, would otherwise come into the chat behind what
  /// it belongs to.
  async fn settles(&self) -> Result<(), Refusal> {
    if self.helpers.go_on() {
      return Err(of_chat(ChatError::Working));
    }
    let last = async {
      self.helpers.idle().await;
      self.kit.desk.unchanging().await;
    };
    let settled = timeout(LONGEST_LAST, last).await;
    settled.map_err(|_| of_chat(ChatError::Working))
  }

  fn forget(&self) -> impl FnOnce(&Forgotten) + Send + 'static {
    let (helpers, door, kit) = (self.helpers.clone(), self.door.clone(), self.kit.clone());
    move |forgotten| {
      helpers.forget(forgotten);
      door.forget_what_was_read();
      kit.desk.approval().forget_programs_allowed_since(forgotten.since);
      kit.computer.forget();
      kit.browser.forget(&[&*forgotten.gone, &forgotten.still_there].concat());
    }
  }

  async fn can_be_used(&self, message: &Message) -> Result<(), Refusal> {
    if let Some(Command::Skill { .. }) = message.command {
      // Else it is the skill that is said to be gone, and nobody hears that the whole folder is.
      self.kit.has_its_folder().await?;
    }
    can_be_used(self.kit.commands(), message).await
  }

  async fn begin(&self) -> Result<MutexGuard<'_, ()>, Refusal> {
    let one_at_a_time = self.beginning.lock().await;
    // Before anything is taken from the agent that works.
    match self.chat.is_answering() {
      true => Err(of_chat(ChatError::Working)),
      false => Ok(one_at_a_time),
    }
  }

  async fn answerer(&self, with: &With, given_up: &CancellationToken) -> Result<Answerer, Refusal> {
    self.kit.chat_history.renew().await;
    Ok(self.answerer_as_offered(with, given_up).await?.0)
  }

  /// With the tools that its instructions tell of, for what the room offers can change at any time.
  async fn answerer_as_offered(
    &self,
    with: &With,
    given_up: &CancellationToken,
  ) -> Result<(Answerer, Vec<ToolDefinition>), Refusal> {
    let settings = self.kit.settings();
    let Begun {
      agent: name,
      account,
      model,
      effort,
    } = begun(&settings, with)?;
    let agent = self.kit.agent(&account).await.map_err(of_settings)?;

    self.kit.renew().await?;
    self.kit.has_its_servers(given_up).await;
    let access = self.kit.computer.access();
    let send_message = SendMessage {
      helpers: Arc::downgrade(&self.helpers),
      others: self.not_for_helpers.others.clone(),
      programs: access.clone(),
    };
    let mut tools: Vec<Arc<dyn Tool>> = Vec::new();
    if settings.general.delegation {
      tools.push(Arc::new(Delegate(Arc::downgrade(&self.helpers), access.clone())));
      tools.push(Arc::new(ListHelpers(Arc::downgrade(&self.helpers))));
    }
    tools.extend(self.kit.computer.tool(agent.sight(model.as_deref()), access));
    *self
      .not_for_helpers
      .for_turn
      .write()
      .unwrap_or_else(PoisonError::into_inner) = ForTurn {
      send_message: Some(Arc::new(send_message)),
      others: tools,
    };
    let offered = self.door.definitions();
    let names = offered.iter().map(|tool| tool.name.clone()).collect();
    let instructions = self.kit.instructions(agent.clone(), names).await?;
    let by = Answerer {
      agent,
      name,
      tools: Arc::new(self.door.used_by(&account)),
      commands: Arc::new(self.kit.commands()),
      around: Arc::new(AroundChat {
        door: self.door.clone(),
        tasks: self.kit.tasks.clone(),
        history: self.kit.chat_history.clone(),
      }),
      account,
      model,
      effort,
      instructions,
      workspace: self.kit.folder.clone().into(),
    };
    Ok((by, offered))
  }

  /// An agent never does more than the windows show. So a stricter mode counts before it is saved, for that is when
  /// they are told, and a looser one after it.
  pub async fn set_mode(&self, mode: Mode) -> Result<(), Refusal> {
    let (chats, chat) = (self.kit.chats(), self.chat.id());
    let (desk, alone) = (self.kit.desk.clone(), self.mode.clone());
    // On a task of its own, so that both are done also when nobody waits for it any more.
    let set = tokio::spawn(async move {
      let _alone = alone.lock().await;
      let approval = desk.approval();
      let before = approval.mode();
      if is_stricter(mode, before) {
        approval.set_mode(mode);
      }
      let saved = chats.set_mode(chat, mode).await;
      approval.set_mode(if saved.is_ok() { mode } else { before });
      saved
    });
    match set.await {
      Ok(set) => set.map_err(of_chat),
      Err(_) => Err(fault()),
    }
  }

  /// The yes to a plan can set the mode, and an agent that hears it goes on at once.
  pub async fn answer(&self, question: u64, reply: Reply) -> Result<(), Refusal> {
    if let Reply::NewChat(_) = reply {
      return self.begins_suggested(question).await;
    }
    let Reply::Plan(PlanReply::Start { allow_edits }) = reply else {
      return self.chat.answer(question, reply).map_err(of_chat);
    };
    let (chat, desk, alone) = (self.chat.clone(), self.kit.desk.clone(), self.mode.clone());
    let answer = tokio::spawn(async move {
      let _alone = alone.lock().await;
      let approval = desk.approval();
      match approval.mode() {
        Mode::Read if allow_edits => {
          let set = || {
            approval.set_mode(Mode::Write);
            approval.set_wants_plan(false);
          };
          chat.answer_and_set_mode(question, reply, Mode::Write, set).await
        }
        // In the other modes somebody has allowed as much already, or more, and that stays.
        _ => chat.answer_and_set(question, reply, || approval.set_wants_plan(false)),
      }
    });
    match answer.await {
      Ok(answered) => answered.map_err(of_chat),
      Err(_) => Err(fault()),
    }
  }

  /// The commands in JavaScript, first of all these: one of them could begin the next turn. Then the agent and every helper, with the
  /// commands that those have started, and what the agent has let go in this turn. All else that it has in the background goes on.
  pub async fn stop(&self) {
    // By the time that the scripts are over it can have ended.
    let before = self.chat.turn();
    self.scripts.stop().await;
    let now = self.chat.turn().filter(|now| Some(*now) != before);
    self.helpers.are_about_to_be_stopped();
    // The agent first, or it would hear that its helpers are stopped and could begin others.
    join(self.chat.stop(), self.helpers.stop_all()).await;
    // One that was given its task at that moment.
    self.helpers.stop_all().await;
    for turn in before.into_iter().chain(now) {
      self.tasks().stop_let_go(turn).await;
    }
  }

  pub async fn stop_helper(&self, helper: u32) {
    self.helpers.stop(helper).await;
  }

  pub async fn go_on_helper(
    &self,
    helper: u32,
    with: Option<&With>,
    given_up: &CancellationToken,
  ) -> Result<(), Refusal> {
    if let Some(with) = with {
      let by = begun(&self.kit.settings(), with)?;
      if self.helpers.agent_of(helper).is_some_and(|agent| agent != by.agent) {
        return Err(refused(told!("helper.of_another_agent", agent = by.agent)));
      }
    }
    if !self.chat.is_answering() {
      self.kit.renew().await?;
      self.kit.has_its_servers(given_up).await;
    }
    let programs = self.kit.computer.access();
    let again = self
      .helpers
      .clone()
      .give_again(helper, with.cloned(), programs, given_up);
    again.await?;
    self.chat.hears_the_person();
    Ok(())
  }

  pub async fn stop_all(&self) {
    self.scripts.stop().await;
    // A message that is just being taken would begin its turn behind our back.
    let _no_other = self.beginning.lock().await;
    self.stop().await;
    self.helpers.idle().await;
    let tasks = self.running();
    join_all(tasks.iter().map(|task| self.tasks().stop(*task))).await;
    // The runner may end after this, and would cut off the hands while they still hold a key down.
    if timeout(LONGEST_LAST, self.kit.desk.at_rest()).await.is_err() {
      tracing::warn!("a call that was stopped does not end");
    }
    self.chat.all_saved().await;
    self.kit.keep_new_folders().await;
  }

  /// True also while something in the chat is not saved yet.
  pub fn works(&self) -> bool {
    // The tasks first: what they tell shows in the chat before they are done with it.
    let tasks_work = !self.running().is_empty() || self.tasks().are_about_to_wake();
    tasks_work || self.helpers.work() || self.beginning.try_lock().is_err() || self.chat.works()
  }

  fn running(&self) -> Vec<u32> {
    let list = self.tasks().watch();
    let running = list.borrow();
    let running = running.iter().filter(|task| !task.state.is_over());
    running.map(|task| task.id).collect()
  }
}

pub(super) async fn prepare_message(message: &mut Message, given_up: &CancellationToken) -> Result<(), Refusal> {
  if message.images.len() > MOST_PICTURES {
    return Err(of_chat(ChatError::TooManyPictures));
  }
  prepare_to_wait(message, given_up).await
}

/// Also with too many pictures, for what a runner before this one has taken goes back as it was.
pub(super) async fn prepare_to_wait(message: &mut Message, given_up: &CancellationToken) -> Result<(), Refusal> {
  message.images = pictures::fit(std::mem::take(&mut message.images), given_up).await?;
  match size(message) > LONGEST_MESSAGE {
    true => Err(refused(told!("chat.message_too_long"))),
    false => Ok(()),
  }
}

struct BytesLeft(usize);

impl io::Write for BytesLeft {
  fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
    self.0 = self.0.checked_sub(bytes.len()).ok_or(io::ErrorKind::FileTooLarge)?;
    Ok(bytes.len())
  }

  fn flush(&mut self) -> io::Result<()> {
    Ok(())
  }
}

pub(super) fn begun(settings: &Settings, with: &With) -> Result<Begun, Refusal> {
  let by = with
    .begun(settings)
    .ok_or_else(|| refused(told!("account.gone_take_another")))?;
  // A row can repeat the agent's name. Leave room for both copies and the rest of the envelope.
  let mut room = BytesLeft((LONGEST - LONGEST_MESSAGE) / 4);
  serde_json::to_writer(&mut room, &by).map_err(|_| refused(told!("chat.choice_too_long")))?;
  Ok(by)
}

pub(super) fn can_be_given(message: &Message) -> Result<(), Refusal> {
  match &message.command {
    Some(Command::Script { name, .. }) if !message.images.is_empty() => {
      Err(refused(told!("script.with_pictures", name)))
    }
    Some(Command::Script { name, .. }) if message.text.contains(MARK) => {
      Err(refused(told!("script.value_missing", name)))
    }
    _ => Ok(()),
  }
}

/// Before the message is in the chat, so that the person still has their words if a skill is gone.
pub(super) async fn can_be_used(commands: OfProject, message: &Message) -> Result<(), Refusal> {
  let Some(command @ Command::Skill { .. }) = message.command.clone() else {
    return Ok(());
  };
  let message = message.text.clone();
  let told = spawn_blocking(move || commands.told(&command, &message, &SoFar::default()).map(drop));
  told.await.map_err(|_| fault())?.map_err(refused)
}

fn is_stricter(mode: Mode, than: Mode) -> bool {
  matches!(
    (mode, than),
    (Mode::Read, Mode::Write | Mode::Autopilot) | (Mode::Write, Mode::Autopilot)
  )
}

impl Drop for Room {
  /// The first look at each of these tells it to end already.
  fn drop(&mut self) {
    self.helpers.end_all();
    self.chat.goal_is_broken_off();
    let _ = self.chat.stop().now_or_never();
    for task in self.running() {
      let _ = self.tasks().stop(task).now_or_never();
    }
  }
}
