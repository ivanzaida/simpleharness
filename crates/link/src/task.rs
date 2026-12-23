//! The commands of a chat, as the person sees them.

use serde::{Deserialize, Serialize};

use crate::question::Who;

/// A command that an agent has started, while it runs and for a while afterwards.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
  /// Its number in the chat. The agents call it by that too.
  pub id: u32,
  /// Who started it.
  pub who: Who,
  /// And with which call, by its [`ToolCall::id`](crate::turn::ToolCall::id).
  pub call: String,
  pub command: String,
  /// The shell that runs it, as the person knows it: `PowerShell`.
  pub shell: String,
  pub folder: String,
  /// What it is for, in a few words of the agent.
  #[serde(default)]
  pub description: Option<String>,
  /// The agent does not wait for it. One that it does wait for is in the list as well, so that the chat can show what
  /// it prints while it runs.
  pub background: bool,
  /// In milliseconds since 1970, like every time in here.
  pub begun: u64,
  pub state: TaskState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
  Running,
  /// The command itself is over, and something that it started is not.
  LeftRunning {
    code: i32,
    /// When the command itself was over.
    at: u64,
  },
  Ended {
    code: i32,
    at: u64,
  },
  /// By the person or by an agent, with everything it had started.
  Stopped {
    at: u64,
  },
}

impl TaskState {
  /// Nothing of it runs any more.
  pub fn is_over(&self) -> bool {
    matches!(self, Self::Ended { .. } | Self::Stopped { .. })
  }
}

/// A piece of what a task has printed, stdout and stderr in the order they came. Whoever follows it asks for the next
/// one from [`Printed::next`] on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Printed {
  /// Where the piece begins, in bytes since the task began. If that is later than what was asked for, the part between
  /// is no longer kept.
  pub from: u64,
  /// As the program wrote it, with its codes for colours.
  pub text: String,
  pub next: u64,
  /// How much there is by now, to begin close to the end of a long one.
  pub total: u64,
  /// Nothing will come after this piece.
  pub over: bool,
}
