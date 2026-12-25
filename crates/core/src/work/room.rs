use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, join_all};
use simpleharness_link::approval::Mode;
use simpleharness_link::changes::Returning;
use simpleharness_link::chat::{ChatId, Message, Reply};
use simpleharness_link::messages::{Refusal, With};
use simpleharness_link::question::PlanReply;
use simpleharness_link::told;
use tokio::sync::{Mutex, MutexGuard};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use crate::agent::{self, Agent};
use crate::browser::Browser;
use crate::conversation::{Answerer, Chat, ChatError, Chats, Forgotten};
use crate::helpers::{Helpers, Past};
use crate::mcp::Servers;
use crate::settings::{SettingsError, SettingsStore};
use crate::tasks::{Outputs, Tasks};
use crate::tools::delegate::Delegate;
use crate::tools::present_plan::PresentPlan;
use crate::tools::tool::{Shelf, Tool};
use crate::tools::web_search::WebSearch;
use crate::tools::{Door, Toolbox};
use crate::work::limits::Limits;
use crate::work::project::Lists;
use crate::work::usage::Usage;
use kit::Kit;
use refusal::{fault, of_chat, of_settings, refused};

pub(super) mod kit;
mod pictures;
pub(super) mod refusal;
mod system;

const LONGEST_LAST: Duration = Duration::from_secs(5);

pub trait Agents: Send + Sync + 'static {
  fn agent<'a>(
    &'a self,
    settings: &'a SettingsStore,
    account: &'a str,
    browser: agent::Browser,
  ) -> BoxFuture<'a, Result<Arc<dyn Agent>, SettingsError>>;
}

pub struct OfSettings;

impl Agents for OfSettings {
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
  /// One for all rooms, for its searches wait for each other.
  pub search: Arc<WebSearch>,
  pub data: PathBuf,
  pub logs: PathBuf,
  pub home: Option<PathBuf>,
  pub outputs: Outputs,
  pub lists: Lists,
}

impl Parts {
  pub(super) async fn agent(&self, account: &str, browser: agent::Browser) -> Result<Arc<dyn Agent>, SettingsError> {
    let agent = self.agents.agent(&self.settings, account, browser).await?;
    Ok(self.limits.watched(account, self.usage.watched(account, agent)))
  }
}

/// Dropping it ends everything that runs, the commands in the background as well. With it goes what the person has
/// allowed for the rest of the chat, and which files its agents have read.
pub struct Room {
  chat: Arc<Chat>,
  kit: Arc<Kit>,
  helpers: Arc<Helpers>,
  /// Nothing on its shelves may hold the helpers, nor they it: neither would ever go.
  door: Arc<Door>,
  not_for_helpers: Arc<NotForHelpers>,
  /// Held while a turn is made ready, until the chat has it.
  beginning: Mutex<()>,
  mode: Arc<Mutex<()>>,
}

struct NotForHelpers {
  present_plan: Arc<dyn Tool>,
  delegate: Arc<dyn Tool>,
  delegates: AtomicBool,
}

impl Shelf for NotForHelpers {
  fn tools(&self) -> Vec<Arc<dyn Tool>> {
    let mut tools = vec![self.present_plan.clone()];
    if self.delegates.load(Ordering::Relaxed) {
      tools.push(self.delegate.clone());
    }
    tools
  }
}

impl Room {
  /// From here on the mode is changed only with [`Room::set_mode`], for the tools have their own copy of it.
  pub async fn open(parts: Arc<Parts>, chat: ChatId) -> Result<Arc<Self>, Refusal> {
    let listed = parts.chats.listed(chat).await.map_err(of_chat)?;
    let chat = parts.chats.chat(chat).await.map_err(of_chat)?;
    let answering = Arc::downgrade(&chat);
    let works = move || answering.upgrade().is_some_and(|chat| chat.is_answering());
    let kit = Kit::open(parts, listed, chat.questions(), chat.changes(), works).await?;
    kit.keep_folders();
    // A turn that the room before this one has left may still be writing down its end, and so may its helper.
    chat.stop().await;
    chat.all_saved().await;
    // Somebody may have changed the mode in there at the last moment.
    let mode = kit.chats().mode(chat.id()).await.map_err(of_chat)?;
    kit.desk.approval().set_mode(mode);
    let past = chat.past_helpers(Past::hear).await.map_err(of_chat)?;
    let helpers = Arc::new(Helpers::new(kit.desk.clone(), kit.clone(), chat.helped(), past));
    let not_for_helpers = Arc::new(NotForHelpers {
      present_plan: Arc::new(PresentPlan::new(chat.questions(), kit.desk.clone())),
      delegate: Arc::new(Delegate(Arc::downgrade(&helpers))),
      delegates: AtomicBool::new(false),
    });
    Ok(Arc::new(Self {
      chat,
      helpers,
      door: Arc::new(Door::new(kit.desk.clone(), kit.shelves(Some(not_for_helpers.clone())))),
      not_for_helpers,
      beginning: Mutex::default(),
      mode: Arc::default(),
      kit,
    }))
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
  pub async fn say(&self, mut message: Message, with: &With, given_up: &CancellationToken) -> Result<(), Refusal> {
    let _one_at_a_time = self.begin().await?;
    message.images = pictures::fit(message.images, given_up).await?;
    let by = self.answerer(with).await?;
    self.chat.say(message, by).await.map_err(of_chat)
  }

  pub async fn try_again(&self, with: &With) -> Result<(), Refusal> {
    let _one_at_a_time = self.begin().await?;
    let by = self.answerer(with).await?;
    self.chat.try_again(by).await.map_err(of_chat)
  }

  pub async fn say_instead(
    &self,
    of: u64,
    mut message: Message,
    with: &With,
    given_up: &CancellationToken,
  ) -> Result<(), Refusal> {
    let _one_at_a_time = self.begin().await?;
    self.settles().await?;
    message.images = pictures::fit(message.images, given_up).await?;
    let by = self.answerer(with).await?;
    let said = self.chat.say_instead(of, message, by, self.kit.reach(), self.forget());
    said.await.map_err(of_chat)
  }

  pub async fn go_back(&self, before: u64, files: HashSet<String>) -> Result<(Message, Vec<Returning>), Refusal> {
    let _one_at_a_time = self.begin().await?;
    self.settles().await?;
    let went_back = self.chat.go_back(before, files, self.kit.reach(), self.forget());
    went_back.await.map_err(of_chat)
  }

  /// What a stopped helper still says, or a call that was changing files, would otherwise come into the chat behind what
  /// it belongs to.
  async fn settles(&self) -> Result<(), Refusal> {
    let last = async {
      self.helpers.idle().await;
      self.kit.desk.unchanging().await;
    };
    let settled = timeout(LONGEST_LAST, last).await;
    settled.map_err(|_| of_chat(ChatError::Working))
  }

  fn forget(&self) -> impl FnOnce(&Forgotten) + Send + 'static {
    let (helpers, door, browser) = (self.helpers.clone(), self.door.clone(), self.kit.browser.clone());
    move |forgotten| {
      helpers.forget(forgotten);
      door.forget_what_was_read();
      browser.forget(&[&*forgotten.gone, &forgotten.still_there].concat());
    }
  }

  async fn begin(&self) -> Result<MutexGuard<'_, ()>, Refusal> {
    let one_at_a_time = self.beginning.lock().await;
    // Before anything is taken from the agent that works.
    match self.chat.is_answering() {
      true => Err(of_chat(ChatError::Working)),
      false => Ok(one_at_a_time),
    }
  }

  async fn answerer(&self, with: &With) -> Result<Answerer, Refusal> {
    let settings = self.kit.settings();
    let Some(account) = settings.account(&with.account) else {
      return Err(refused(told!("account.gone_take_another")));
    };
    let agent = self.kit.agent(&account.id).await.map_err(of_settings)?;
    let (model, effort) = match &with.model {
      Some(model) => (Some(model.clone()), with.effort.clone()),
      // The effort that is set for the account goes with the model that is.
      None => (
        account.model.clone(),
        with.effort.clone().or_else(|| account.effort.clone()),
      ),
    };

    self.kit.renew().await?;
    let delegates = &self.not_for_helpers.delegates;
    delegates.store(settings.general.delegation, Ordering::Relaxed);
    let offered = self.door.definitions().into_iter().map(|tool| tool.name).collect();
    let instructions = self.kit.instructions(agent.clone(), offered, false).await?;
    Ok(Answerer {
      agent,
      name: account.agent.name().into(),
      account: account.id.clone(),
      model,
      effort,
      instructions,
      workspace: self.kit.project.clone().into(),
      tools: Arc::new(self.door.used_by(&account.id)),
    })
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
    if !matches!(reply, Reply::Plan(PlanReply::Start { allow_edits: true })) {
      return self.chat.answer(question, reply).map_err(of_chat);
    }
    let (chat, desk, alone) = (self.chat.clone(), self.kit.desk.clone(), self.mode.clone());
    let answer = tokio::spawn(async move {
      let _alone = alone.lock().await;
      let approval = desk.approval();
      match approval.mode() {
        Mode::Read => {
          let set = || approval.set_mode(Mode::Write);
          chat.answer_and_set_mode(question, reply, Mode::Write, set).await
        }
        // Somebody has allowed as much already, or more, and that stays.
        Mode::Write | Mode::Autopilot => chat.answer(question, reply),
      }
    });
    match answer.await {
      Ok(answered) => answered.map_err(of_chat),
      Err(_) => Err(fault()),
    }
  }

  pub async fn stop_all(&self) {
    // A message that is just being taken would begin its turn behind our back.
    let _no_other = self.beginning.lock().await;
    self.chat.stop().await;
    self.helpers.idle().await;
    let tasks = self.running();
    join_all(tasks.iter().map(|task| self.tasks().stop(*task))).await;
    self.chat.all_saved().await;
    self.kit.keep_new_folders().await;
  }

  /// True also while something in the chat is not saved yet.
  pub fn works(&self) -> bool {
    self.beginning.try_lock().is_err() || self.chat.works() || !self.running().is_empty()
  }

  fn running(&self) -> Vec<u32> {
    let list = self.tasks().watch();
    let running = list.borrow();
    let running = running.iter().filter(|task| !task.state.is_over());
    running.map(|task| task.id).collect()
  }
}

fn is_stricter(mode: Mode, than: Mode) -> bool {
  matches!(
    (mode, than),
    (Mode::Read, Mode::Write | Mode::Autopilot) | (Mode::Write, Mode::Autopilot)
  )
}

impl Drop for Room {
  /// The first look at each of these tells it to end already. The helper goes with the call that wanted it.
  fn drop(&mut self) {
    let _ = self.chat.stop().now_or_never();
    for task in self.running() {
      let _ = self.tasks().stop(task).now_or_never();
    }
  }
}
