//! The tools, the same for every agent.

use futures_util::future::BoxFuture;
use serde_json::Value;

mod apply_patch;
pub mod approval;
mod ask_user;
pub mod change;
mod commands;
mod delegate;
mod door;
mod edit_file;
mod find_tools;
mod list_files;
pub mod log;
pub mod path;
mod read_file;
mod replacement;
mod search;
mod skill;
pub mod text;
pub mod tool;
mod update_plan;
mod web_fetch;
mod web_search;
mod write_file;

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
