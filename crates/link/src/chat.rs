use serde::{Deserialize, Serialize};

use crate::approval::{Approval, Decision, Mode};
use crate::changes::Edited;
use crate::question::{Choice, Picked, Who};
use crate::turn::{Ended, Helped, Image, Step};

/// The one of a deleted chat is not given to another.
pub type ChatId = u64;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed {
  pub id: ChatId,
  pub project: String,
  /// One line of 200 characters at most. Empty until somebody has said something in words and not only with a picture.
  pub title: String,
  /// In milliseconds since 1970, like the next one.
  pub begun: u64,
  /// Whoever follows the list is told of it only when a turn begins and when it ends.
  pub changed: u64,
  pub put_away: bool,
  pub mode: Mode,
  pub now: Now,
  /// While a turn runs, this is still about the one before it.
  pub ended: Option<Outcome>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
  Done,
  Failed,
  Stopped,
  Interrupted,
}

impl From<&Ended> for Outcome {
  fn from(ended: &Ended) -> Self {
    match ended {
      Ended::Done => Self::Done,
      Ended::Failed(_) => Self::Failed,
      Ended::Stopped => Self::Stopped,
      Ended::Interrupted => Self::Interrupted,
    }
  }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Now {
  #[default]
  Idle,
  Working,
  Waiting,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
  pub text: String,
  #[serde(default)]
  pub images: Vec<Image>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
  /// Each entry counts one, and a piece of text its bytes: what comes after a number is also the rest of a joined text.
  /// None is given twice in a chat, not even after a crash or for what somebody has gone back behind, so a chat leaves many
  /// out.
  pub number: u64,
  /// In milliseconds since 1970.
  pub at: u64,
  pub what: What,
  /// Those of a message or of a tool's answer, whose own `images` are empty here.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub pictures: Vec<Picture>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Next {
  Entries(Vec<Entry>),
  /// Nothing behind this number is in the chat any more: a crash took it before it was saved, or somebody has gone back.
  /// It is said to a window that never had any of it too, for it may wait for the number of [`Reply::Opened`].
  ///
  /// [`Reply::Opened`]: crate::messages::Reply::Opened
  Back(u64),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picture {
  /// The same picture has the same name, but only within its chat.
  pub name: String,
  pub media_type: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
  Said(String),
  /// Without a message before it, it tries the last one again.
  Begun(Begun),
  Step(Step),
  /// Can still come after the end of the turn, if that was stopped.
  Helped(Helped),
  /// Comes before the result of the call, but can come before its step, and after the end of a turn that was stopped.
  Changed(Changed),
  /// Can come before the step of the call that it is about. `question` in the next two is the number of this entry.
  Asked {
    who: Who,
    question: Question,
  },
  Answered {
    question: u64,
    reply: Reply,
  },
  Withdrawn {
    question: u64,
  },
  Ended(Ended),
  /// All before it is a copy from another chat, which can have another title since then, or be gone.
  GoesOnFrom {
    chat: ChatId,
    title: String,
  },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changed {
  /// The [`ToolCall::id`](crate::turn::ToolCall::id), or one that no step has if its step could not be found out.
  pub call: String,
  pub files: Vec<Edited>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Begun {
  pub agent: String,
  /// The id, although `agent` is the name that the person knows.
  pub account: String,
  pub model: Option<String>,
  pub effort: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Question {
  Approval(Approval),
  Choices(Vec<Choice>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
  Decision(Decision),
  /// One for each choice, in their order.
  Picked(Vec<Picked>),
  /// Closed without an answer. It means no.
  Dropped,
}
