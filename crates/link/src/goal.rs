use serde::{Deserialize, Serialize};

use crate::messages::With;
use crate::told::Told;

/// In characters.
pub const LONGEST: usize = 4000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Goal {
  pub condition: String,
  #[serde(default)]
  pub check: Check,
  pub state: State,
  /// In milliseconds, without what has gone by since `since`.
  #[serde(default)]
  pub worked: u64,
  /// In milliseconds since 1970, and only while it is at work.
  #[serde(default)]
  pub since: Option<u64>,
  /// Of what a command has printed it has only the end.
  #[serde(default)]
  pub last: Option<Checked>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Check {
  #[default]
  ByModel,
  Command(Run),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
  pub command: String,
  /// The usual one if there is none.
  #[serde(default)]
  pub shell: Option<String>,
  /// Only where it is not that of the chat.
  #[serde(default)]
  pub folder: Option<String>,
}

impl Run {
  pub fn in_folder_of_chat(command: impl Into<String>) -> Self {
    Self {
      command: command.into(),
      shell: None,
      folder: None,
    }
  }

  /// Nothing shows the shell.
  pub fn looks_like(&self, other: &Self) -> bool {
    (&self.command, &self.folder) == (&other.command, &other.folder)
  }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
  AtWork,
  WaitsForOthers,
  Checking,
  Paused,
  Reached,
  StandsStill(Why),
}

impl State {
  pub fn is_at_work(&self) -> bool {
    matches!(self, Self::AtWork | Self::WaitsForOthers | Self::Checking)
  }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
  NoProgress,
  AtLimit {
    account: String,
    /// In milliseconds since 1970.
    until: Option<u64>,
  },
  WantsPlan,
  Interrupted,
  CannotCheck(Told),
  Failed(Told),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checked {
  pub condition: String,
  pub by: By,
  pub holds: bool,
  pub said: String,
  /// In milliseconds.
  pub took: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
  Command {
    command: String,
    #[serde(default)]
    folder: Option<String>,
    code: i32,
  },
  Model {
    name: String,
    /// 0 if the agent does not say it.
    tokens: u64,
  },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfGoal {
  /// A turn that goes on comes to its end.
  Pause,
  GoOn(With),
  End,
  /// Counts at once, also while it is being checked in another way.
  CheckWith(Check),
}
