use serde::{Deserialize, Serialize};

use crate::messages::With;
use crate::told::Told;

/// In characters.
pub const LONGEST: usize = 4000;

/// A chat has one at most, and [`Command::Goal`](crate::commands::Command::Goal) begins it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Goal {
  pub condition: String,
  #[serde(default)]
  pub check: Check,
  pub state: State,
  /// In milliseconds, without what has gone by since `since`. What it was paused or stood still is not in it.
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
  Command(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
  AtWork,
  /// For a helper or a command in the background: until they are done, nothing is checked.
  WaitsForOthers,
  Checking,
  Paused,
  Reached,
  /// A word of the person has it go on, as [`OfGoal::GoOn`] does.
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
    /// The id.
    account: String,
    /// In milliseconds since 1970.
    until: Option<u64>,
  },
  /// The person wants to see a plan first and has not said yes to one, so nobody can do more than read.
  WantsPlan,
  /// The runner ended while it was at work.
  Interrupted,
  CannotCheck(Told),
  Failed(Told),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checked {
  pub condition: String,
  pub by: By,
  pub holds: bool,
  /// What the command has printed, or why the model thinks so.
  pub said: String,
  /// In milliseconds.
  pub took: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
  Command {
    command: String,
    code: i32,
  },
  Model {
    /// As the person knows it.
    name: String,
    /// All that went there and came back. 0 if the agent does not say it.
    tokens: u64,
  },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfGoal {
  /// A turn that goes on comes to its end.
  Pause,
  GoOn(With),
  /// It is gone, also one that is reached.
  End,
  /// Counts at once, also while it is being checked in another way.
  CheckWith(Check),
}
