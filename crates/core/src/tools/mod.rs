//! The tools, the same for every agent.

use futures_util::future::BoxFuture;
use serde_json::Value;

pub mod apply_patch;
pub mod approval;
pub mod ask_user;
pub mod change;
pub mod commands;
pub mod delegate;
mod door;
pub mod edit_file;
pub mod find_tools;
pub mod list_files;
pub mod log;
pub mod path;
pub(crate) mod picture;
pub mod read_file;
mod replacement;
pub mod search;
pub mod skill;
pub mod text;
pub mod tool;
pub mod update_plan;
pub mod web_fetch;
pub mod web_search;
pub mod write_file;

pub use door::{Desk, Door, Setup};
pub use edit_file::EditFile;
pub use read_file::ReadFile;
pub use simpleharness_link::turn::{Image, ToolAnswer, ToolCall};

/// The one door, as an agent sees it: the tool server and our own loop reach the tools only through this. [`Door`] is the
/// real one.
pub trait Toolbox: Send + Sync + 'static {
  fn definitions(&self) -> Vec<ToolDefinition>;

  /// Checks a call, runs it and logs it. `agent` is who asks, for the log. A refusal and a failure are answers as well,
  /// and so is a tool that does not exist.
  ///
  /// Dropping the future gives the call up. What it had changed by then is in the log all the same.
  fn call<'a>(&'a self, agent: &'a str, call: ToolCall) -> BoxFuture<'a, ToolAnswer>;
}

#[derive(Clone, Debug)]
pub struct ToolDefinition {
  pub name: String,
  /// For the model: what it does, and when to take it.
  pub description: String,
  /// The arguments, as a JSON schema of an object.
  pub parameters: Value,
}
