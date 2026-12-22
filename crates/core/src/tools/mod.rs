//! The tools, the same for every agent.

use futures_util::future::BoxFuture;
use serde_json::Value;

mod edit_file;
mod files;
pub mod log;
mod path;
mod read_file;
mod replacement;

pub use files::FileTools;

/// The one door: the tool server and our own loop reach the tools only through this.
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

#[derive(Clone, Debug, PartialEq)]
pub struct ToolCall {
  /// Joins the call and its answer. Whoever makes the call chooses it.
  pub id: String,
  pub tool: String,
  pub arguments: Value,
}

/// What the model reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolAnswer {
  pub text: String,
  /// The call was refused or failed. The text then says what to do instead.
  pub failed: bool,
}

impl ToolAnswer {
  pub fn ok(text: impl Into<String>) -> Self {
    Self {
      text: text.into(),
      failed: false,
    }
  }

  pub fn failed(text: impl Into<String>) -> Self {
    Self {
      text: text.into(),
      failed: true,
    }
  }
}
