use serde::{Deserialize, Serialize};

use crate::chat::ChatId;
use crate::told::Told;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Party {
  /// Another chat of the same project, with the title that it had then.
  Chat {
    chat: ChatId,
    title: String,
    /// The one that has written from there. Empty in what an older runner has kept, and for the chat that is written to.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    agent: String,
  },
  /// The agent of the chat in which this stands, by the name that the person knows.
  Agent(String),
  Helper {
    helper: u32,
    name: String,
  },
}

impl Party {
  pub fn chat(&self) -> Option<ChatId> {
    match self {
      Self::Chat { chat, .. } => Some(*chat),
      _ => None,
    }
  }

  pub fn helper(&self) -> Option<u32> {
    match self {
      Self::Helper { helper, .. } => Some(*helper),
      _ => None,
    }
  }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mail {
  pub from: Party,
  pub to: Party,
  /// The [`ToolCall::id`](crate::turn::ToolCall::id) with which it was written.
  pub written_by: String,
  /// The number of the entry with that call, for agents use the ID of a call more than once. `None` in older chats, for a message to
  /// or from another chat, and if the call came before its entry: then its ID is the only one of its kind.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub entry: Option<u64>,
  /// In milliseconds since 1970.
  pub at: u64,
  pub text: String,
  /// Whoever has written it does nothing else until the answer is there.
  #[serde(default)]
  pub waits: bool,
  #[serde(default)]
  pub is_task: bool,
  /// Then it is back with whoever has written it, and nobody has read it.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub unread: Option<Told>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotRead {
  pub from: ChatId,
  pub to: ChatId,
  /// As in [`Mail`], like `at`.
  pub written_by: String,
  pub at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldFile {
  /// Never given twice.
  pub id: u64,
  pub project: String,
  /// As the agent that holds it calls it.
  pub path: String,
  pub chat: ChatId,
  /// In milliseconds since 1970.
  pub since: u64,
  pub why: String,
  /// The chats that wanted to change it, the first one first. They go on once it is free.
  #[serde(default)]
  pub refused: Vec<ChatId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfFile {
  pub file: String,
  pub at: u64,
  pub now: FileNow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileNow {
  /// For a chat that was refused it.
  Free,
  /// For the chat that has held it: the person has released it.
  Released,
}

/// The title is that of the other chat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedToGoOn {
  pub with: ChatId,
  pub title: String,
  pub messages: u32,
  /// Both chats show the question, but only the agent of one of them has asked it.
  #[serde(default)]
  pub is_asked_here: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestedChat {
  pub name: String,
  pub brief: String,
  pub by: crate::chat::Begun,
  pub mode: crate::approval::Mode,
}
