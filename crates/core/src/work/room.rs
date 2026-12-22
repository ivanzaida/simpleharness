//! What works in one chat: its agent, the helpers, the commands, and the tools they all have in common.

use std::path::PathBuf;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, Message};
use simpleharness_link::messages::{Refusal, With};

use crate::agent::{self, Agent};
use crate::browser::Browser;
use crate::conversation::{Chat, Chats};
use crate::helpers::Helpers;
use crate::mcp::Servers;
use crate::settings::{SettingsError, SettingsStore};
use crate::tasks::Tasks;
use crate::tools::web_search::Engine;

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
  pub servers: Arc<Servers>,
  pub browser: Arc<Browser>,
  pub engine: Engine,
  /// Of the tool logs. Each chat has one file in there, by its number: `12.jsonl`.
  pub logs: PathBuf,
  /// The person's own folder, where they keep skills for all projects.
  pub home: Option<PathBuf>,
}

/// One chat at work. It is made when something is to be done in the chat, and stays as long as something runs in it.
/// Dropping it ends everything that runs, the commands in the background as well.
///
/// An error is for the person.
pub struct Room;

impl Room {
  /// The chat with its project, its mode and its helpers as they were left.
  pub async fn open(_parts: Arc<Parts>, _chat: ChatId) -> Result<Arc<Self>, Refusal> {
    unimplemented!("task 19 of modules/finish-core.md")
  }

  pub fn chat(&self) -> &Arc<Chat> {
    unimplemented!("task 19 of modules/finish-core.md")
  }

  /// Its commands, in front and in the background.
  pub fn tasks(&self) -> &Tasks {
    unimplemented!("task 19 of modules/finish-core.md")
  }

  pub fn helpers(&self) -> &Arc<Helpers> {
    unimplemented!("task 19 of modules/finish-core.md")
  }

  /// Lets the agent of an account answer a message, as the account and the project are set now. It comes back when the
  /// message is saved.
  pub async fn say(&self, _message: Message, _with: &With) -> Result<(), Refusal> {
    unimplemented!("task 19 of modules/finish-core.md")
  }

  /// Lets an agent, the same or another, answer the last message once more.
  pub async fn try_again(&self, _with: &With) -> Result<(), Refusal> {
    unimplemented!("task 19 of modules/finish-core.md")
  }

  /// Saves the mode, and it counts from the next call of a tool on. Of two at the same time the one that is saved last
  /// counts, too: an agent must never work in Autopilot while the chat says something else.
  pub async fn set_mode(&self, _mode: Mode) -> Result<(), Refusal> {
    unimplemented!("task 19 of modules/finish-core.md")
  }

  /// Stops the agent, its helper and every command, and waits until all of it is gone.
  pub async fn stop_all(&self) {
    unimplemented!("task 19 of modules/finish-core.md")
  }

  /// An agent, a helper or a command works in it.
  pub fn works(&self) -> bool {
    unimplemented!("task 19 of modules/finish-core.md")
  }
}
