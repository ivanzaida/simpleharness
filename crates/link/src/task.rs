use serde::{Deserialize, Serialize};

use crate::question::Who;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
  pub id: u32,
  pub who: Who,
  pub call: String,
  pub command: String,
  /// Empty if it was started without one.
  pub shell: String,
  pub folder: String,
  #[serde(default)]
  pub description: Option<String>,
  /// One that the agent waits for is in the list as well.
  pub background: bool,
  /// In milliseconds since 1970, like every time in here.
  pub begun: u64,
  pub state: TaskState,
  /// The person has started it there, and no agent types into it, stops it or is woken by it. The agent of `who` and `call` are
  /// empty then.
  #[serde(default)]
  pub from_terminal: bool,
}

impl Task {
  pub fn can_go_to_terminal(&self) -> bool {
    self.from_terminal && !self.state.is_over()
  }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
  Running,
  /// The command itself is over, and something that it started is not.
  LeftRunning {
    code: i32,
    at: u64,
  },
  Ended {
    code: i32,
    at: u64,
  },
  Stopped {
    at: u64,
  },
}

impl TaskState {
  pub fn is_over(&self) -> bool {
    matches!(self, Self::Ended { .. } | Self::Stopped { .. })
  }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Printed {
  /// In bytes since the task began. If it is later than what was asked for, the part between is no longer kept.
  pub from: u64,
  /// With its codes for colours.
  pub text: String,
  pub next: u64,
  pub total: u64,
  pub over: bool,
}
