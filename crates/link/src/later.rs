use serde::{Deserialize, Serialize};

use crate::chat::{Begun, Picture};
use crate::commands::Command;

/// A day and a time of day are what the clock of the runner's computer says, whichever zone it is in by then.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct When {
  pub first: First,
  #[serde(default)]
  pub every: Option<Every>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum First {
  InMinutes(u32),
  /// `2026-12-10T09:00`. Refused if that is over, or if there is no such day or time.
  At(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Every {
  Day,
  /// Monday to Friday. The first time is then the first such day.
  Weekday,
  /// Five at least.
  Minutes(u32),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Times {
  /// In milliseconds since 1970.
  pub next: u64,
  #[serde(default)]
  pub every: Option<Every>,
  /// `09:00`, as it was chosen. `next` is another time on the day on which summer time leaves this one out.
  pub clock: String,
  /// `None` also if it goes on until somebody takes it out.
  #[serde(default)]
  pub end: Option<End>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct End {
  /// In milliseconds since 1970.
  pub last: u64,
  pub times_left: u32,
}

/// Those that were missed count as well.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OneOf {
  pub number: u32,
  pub all: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Written")]
pub struct PlannedBy {
  pub agent: String,
  /// `None` also if somebody has sent it before its time.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub one_of: Option<OneOf>,
}

/// The first chats with planned messages have only the name.
#[derive(Deserialize)]
#[serde(untagged)]
enum Written {
  Name(String),
  Whole {
    agent: String,
    #[serde(default)]
    one_of: Option<OneOf>,
  },
}

impl From<Written> for PlannedBy {
  fn from(written: Written) -> Self {
    let (agent, one_of) = match written {
      Written::Name(agent) => (agent, None),
      Written::Whole { agent, one_of } => (agent, one_of),
    };
    Self { agent, one_of }
  }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Planned {
  /// No entry and no message that waits has the same. One that goes only once keeps it when it has to wait.
  pub number: u64,
  pub words: String,
  pub pictures: Vec<Picture>,
  pub by: Begun,
  pub times: Times,
  /// The name of the agent, if none of it is from the person.
  #[serde(default)]
  pub planned_by: Option<String>,
  #[serde(default)]
  pub command: Option<Command>,
}
