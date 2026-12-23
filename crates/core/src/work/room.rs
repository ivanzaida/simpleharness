//! What works in one chat: its agent, the helpers, the commands, and the tools they all have in common.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, join_all};
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, Message};
use simpleharness_link::messages::{Refusal, With};
use tokio::sync::{Mutex, MutexGuard};
use tokio_util::sync::CancellationToken;

use crate::agent::{self, Agent};
use crate::browser::Browser;
use crate::conversation::{Answerer, Chat, ChatError, Chats};
use crate::helpers::Helpers;
use crate::mcp::Servers;
use crate::settings::{SettingsError, SettingsStore};
use crate::tasks::{Outputs, Tasks};
use crate::tools::delegate::Delegate;
use crate::tools::tool::{Shelf, Tool};
use crate::tools::web_search::Engine;
use crate::tools::{Door, Toolbox};
use crate::work::limits::Limits;
use kit::Kit;
use refusal::{fault, of_chat, of_settings, refused};

pub(super) mod kit;
mod pictures;
pub(super) mod refusal;
mod system;

/// Makes the agent of an account, as it is set now.
pub trait Agents: Send + Sync + 'static {
  /// `browser` is where the person can sign in to it.
  fn agent<'a>(
    &'a self,
    settings: &'a SettingsStore,
    account: &'a str,
    browser: agent::Browser,
  ) -> BoxFuture<'a, Result<Arc<dyn Agent>, SettingsError>>;
}

/// The real ones.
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

/// What all chats of a runner have in common.
pub struct Parts {
  pub chats: Arc<Chats>,
  pub settings: Arc<SettingsStore>,
  pub agents: Arc<dyn Agents>,
  pub limits: Limits,
  pub servers: Arc<Servers>,
  pub browser: Arc<Browser>,
  pub engine: Engine,
  /// The runner's own folder, with all that it keeps. No agent gets at it without asking.
  pub data: PathBuf,
  /// Of the tool logs. Each chat has one file in there, by its number: `12.jsonl`.
  pub logs: PathBuf,
  /// The person's own folder, where they keep skills for all projects.
  pub home: Option<PathBuf>,
  /// What the commands of all chats have printed.
  pub outputs: Outputs,
}

/// One chat at work. It is made when something is to be done in the chat, and stays as long as something runs in it.
/// Dropping it ends everything that runs, the commands in the background as well.
///
/// What the person has allowed for the rest of the chat is in here, and which files its agents have read. So the longer it
/// is kept, the less they are asked again. There is one for a chat at a time: another one waits for the first to go.
///
/// An error is for the person.
pub struct Room {
  chat: Arc<Chat>,
  kit: Arc<Kit>,
  helpers: Arc<Helpers>,
  /// Of the agent that answers. Nothing on its shelves holds the helpers, nor do they hold it.
  door: Arc<Door>,
  delegating: Arc<Delegating>,
  /// Held while a turn is made ready, until the chat has it.
  beginning: Mutex<()>,
  /// Held while the mode is saved and told.
  mode: Arc<Mutex<()>>,
}

/// `delegate`, unless the person wants every agent to work alone.
struct Delegating {
  delegate: Arc<dyn Tool>,
  /// As it was set when the last turn began.
  on: AtomicBool,
}

impl Shelf for Delegating {
  fn tools(&self) -> Vec<Arc<dyn Tool>> {
    match self.on.load(Ordering::Relaxed) {
      true => vec![self.delegate.clone()],
      false => Vec::new(),
    }
  }
}

impl Room {
  /// The chat with its project, its mode and its helpers as they were left. From here on its mode is changed only with
  /// [`Room::set_mode`].
  pub async fn open(parts: Arc<Parts>, chat: ChatId) -> Result<Arc<Self>, Refusal> {
    let listed = parts.chats.listed(chat).await.map_err(of_chat)?;
    let chat = parts.chats.chat(chat).await.map_err(of_chat)?;
    let kit = Kit::open(parts, listed, chat.questions(), chat.changes()).await?;
    kit.keep_folders();
    // The room before this one has let go of everything. If it left a turn, the end of that is just being written down.
    chat.stop().await;
    // Somebody may have changed the mode in there at the last moment.
    let mode = kit.chats().mode(chat.id()).await.map_err(of_chat)?;
    kit.desk.approval().set_mode(mode);
    let past = chat.past_helpers().await.map_err(of_chat)?;
    let helpers = Arc::new(Helpers::new(kit.desk.clone(), kit.clone(), chat.helped(), &past));
    let delegating = Arc::new(Delegating {
      delegate: Arc::new(Delegate(Arc::downgrade(&helpers))),
      on: AtomicBool::new(false),
    });
    Ok(Arc::new(Self {
      chat,
      helpers,
      door: Arc::new(Door::new(kit.desk.clone(), kit.shelves(Some(delegating.clone())))),
      delegating,
      beginning: Mutex::default(),
      mode: Arc::default(),
      kit,
    }))
  }

  pub fn chat(&self) -> &Arc<Chat> {
    &self.chat
  }

  /// Its commands, in front and in the background. Whoever waits for what one prints takes a copy of this and not the
  /// room, which would stay for that long.
  pub fn tasks(&self) -> &Tasks {
    &self.kit.tasks
  }

  pub fn helpers(&self) -> &Arc<Helpers> {
    &self.helpers
  }

  /// Lets the agent of an account answer a message, as the account and the project are set now. It comes back when the
  /// message is saved, or could not be: then the turn fails. Its pictures can take seconds before that, but not once it is
  /// `given_up`.
  pub async fn say(&self, mut message: Message, with: &With, given_up: &CancellationToken) -> Result<(), Refusal> {
    let _one_at_a_time = self.begin().await?;
    message.images = pictures::fit(message.images, given_up).await?;
    let by = self.answerer(with).await?;
    self.chat.say(message, by).await.map_err(of_chat)
  }

  /// Lets an agent, the same or another, answer the last message once more.
  pub async fn try_again(&self, with: &With) -> Result<(), Refusal> {
    let _one_at_a_time = self.begin().await?;
    let by = self.answerer(with).await?;
    self.chat.try_again(by).await.map_err(of_chat)
  }

  /// Waits until a turn can be made ready. No other turn can begin while the guard is held.
  async fn begin(&self) -> Result<MutexGuard<'_, ()>, Refusal> {
    let one_at_a_time = self.beginning.lock().await;
    // Before anything is taken from the agent that works.
    match self.chat.is_answering() {
      true => Err(of_chat(ChatError::Working)),
      false => Ok(one_at_a_time),
    }
  }

  /// Who works on the next turn, and with what: all of it as it is set and on disk now.
  async fn answerer(&self, with: &With) -> Result<Answerer, Refusal> {
    let settings = self.kit.settings();
    let Some(account) = settings.account(&with.account) else {
      return Err(refused("This account is no longer there. Take another one."));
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
    self.delegating.on.store(settings.general.delegation, Ordering::Relaxed);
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
      tools: self.door.clone(),
    })
  }

  /// Saves the mode, and it counts from the next call of a tool on. If it cannot be saved, the one before goes on.
  ///
  /// An agent never does more than what the windows show. So a stricter mode counts before it is saved, for that is when
  /// they are told, and a looser one after it. Of two at the same time the one that is saved last counts, too.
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

  /// Stops the agent, its helper and every command, and waits until all of it is gone.
  pub async fn stop_all(&self) {
    // A message that is just being taken would begin its turn behind our back.
    let _no_other = self.beginning.lock().await;
    self.chat.stop().await;
    self.helpers.idle().await;
    let tasks = self.running();
    join_all(tasks.iter().map(|task| self.tasks().stop(*task))).await;
    self.kit.keep_new_folders().await;
  }

  /// An agent, a helper or a command works in it, or is about to. Also while something in the chat is not saved yet.
  pub fn works(&self) -> bool {
    self.beginning.try_lock().is_err() || self.chat.works() || !self.running().is_empty()
  }

  /// The commands that are not over.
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
  /// The chat holds the agent that works, and lives on. The first look at each of these tells it to end, and nobody has to
  /// be there when it does: the helper goes with the call that wanted it, and the rest once nobody holds it any more.
  fn drop(&mut self) {
    let _ = self.chat.stop().now_or_never();
    for task in self.running() {
      let _ = self.tasks().stop(task).now_or_never();
    }
  }
}
