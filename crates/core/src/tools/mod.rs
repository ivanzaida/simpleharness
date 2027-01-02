use futures_util::future::BoxFuture;
use serde_json::Value;

pub mod apply_patch;
pub mod approval;
pub mod ask_user;
pub mod browser;
pub mod change;
mod changing;
pub(crate) mod chat_history;
pub mod chats;
pub mod commands;
pub mod computer;
pub mod delegate;
pub(crate) mod door;
pub mod edit_file;
pub mod find_tools;
pub mod helpers;
pub(crate) mod in_worktrees;
pub mod list_files;
pub mod log;
pub mod path;
pub(crate) mod picture;
pub(crate) mod plan_first;
pub mod present_plan;
pub mod read_file;
pub(crate) mod replacement;
pub mod schedule;
pub mod search;
pub mod send_message;
pub mod skill;
pub mod steered;
pub mod terminal;
pub mod text;
pub mod tool;
pub mod update_plan;
pub mod web_fetch;
pub mod web_search;
pub mod worktree;
pub mod write_file;
pub mod written;

pub use door::{Aside, Desk, Door, Setup, WhyNot};
pub use edit_file::EditFile;
pub use read_file::ReadFile;
pub use simpleharness_link::turn::{Image, ToolAnswer, ToolCall};

pub trait Toolbox: Send + Sync + 'static {
  fn definitions(&self) -> Vec<ToolDefinition>;

  fn context_changed(&self) {}

  /// Dropping the future gives the call up. What it had changed by then is in the log all the same.
  fn call<'a>(&'a self, agent: &'a str, call: ToolCall) -> BoxFuture<'a, ToolAnswer>;
}

#[derive(Clone, Debug)]
pub struct ToolDefinition {
  pub name: String,
  pub description: String,
  /// A JSON schema of an object.
  pub parameters: Value,
}
