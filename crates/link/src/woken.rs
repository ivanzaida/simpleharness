use serde::{Deserialize, Serialize};

use crate::chat::Begun;
use crate::helper::OfHelper;
use crate::mail::{Mail, OfFile};
use crate::messages::Refusal;
use crate::question::Who;

/// Chats of older versions have only tasks, written as here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Became {
  Task(Box<OfTask>),
  Helper(Box<OfHelper>),
  Mail(Box<Mail>),
  File(Box<OfFile>),
}

impl Became {
  pub fn begun(&self) -> u64 {
    match self {
      Self::Task(of) => of.begun,
      Self::Helper(of) => of.begun,
      Self::Mail(of) => of.at,
      Self::File(of) => of.at,
    }
  }

  pub fn task(&self) -> Option<&OfTask> {
    match self {
      Self::Task(of) => Some(of),
      _ => None,
    }
  }

  pub fn helper(&self) -> Option<&OfHelper> {
    match self {
      Self::Helper(of) => Some(of),
      _ => None,
    }
  }

  pub fn mail(&self) -> Option<&Mail> {
    match self {
      Self::Mail(of) => Some(of),
      _ => None,
    }
  }
}

impl From<OfTask> for Became {
  fn from(of: OfTask) -> Self {
    Self::Task(of.into())
  }
}

impl From<Mail> for Became {
  fn from(of: Mail) -> Self {
    Self::Mail(of.into())
  }
}

impl From<OfFile> for Became {
  fn from(of: OfFile) -> Self {
    Self::File(of.into())
  }
}

impl From<OfHelper> for Became {
  fn from(of: OfHelper) -> Self {
    Self::Helper(of.into())
  }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfTask {
  /// Each runner counts from 1. So it is the [`Task`](crate::task::Task) with this number only if that has the same `begun`.
  pub task: u32,
  pub who: Who,
  pub call: String,
  pub command: String,
  /// In the words of its agent. Chats of older versions have them only in the call.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub description: Option<String>,
  pub begun: u64,
  /// `None` if it has only printed what its agent waits for.
  pub ended: Option<TaskEnd>,
  /// Only the first of those that its agent waits for, without colours, and a long one is cut. They can have come after the end
  /// if something is left running.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub lines: Vec<String>,
  #[serde(default)]
  pub more_lines: u64,
  /// Only once it has ended: what its agent had not read, cut as for `task_output`.
  #[serde(default)]
  pub printed: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskEnd {
  pub code: i32,
  /// In milliseconds since 1970, like `begun`.
  pub at: u64,
  /// As in [`TaskState::LeftRunning`](crate::task::TaskState::LeftRunning).
  #[serde(default)]
  pub left_running: bool,
}

/// It stands behind the last entry of the chat, and becomes an entry when its agent gets it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Untold {
  /// Never given twice in a chat, and neither a message that waits nor an entry has it.
  pub number: u64,
  pub of: Became,
  /// For a command of a helper it is the one that the helper works for.
  pub by: Begun,
  /// `None` as long as it goes by itself: after the step of the agent that works, or with the next turn. A helper that the person has
  /// stopped begins no turn, and is told with whatever comes next.
  pub held: Option<Held>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Held {
  /// Somebody has stopped the chat or gone back in it, or the runner has begun anew. Until the person says something.
  UntilAWord,
  Refused(Refusal),
  /// So many turns began by themselves since the person has said something.
  Enough(u64),
}
