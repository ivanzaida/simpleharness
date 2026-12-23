//! What a chat consists of.
//!
//! A chat is a list of entries that only grows. Whoever shows it keeps the number of the last entry it got and asks for
//! what comes after that one. Only a crash of the runner can take entries back, see [`Next::Back`].

use serde::{Deserialize, Serialize};

use crate::approval::{Approval, Decision, Mode};
use crate::changes::Edited;
use crate::question::{Choice, Picked, Who};
use crate::turn::{Ended, Helped, Image, Step};

/// The number of a chat. The one of a deleted chat is not given to another.
pub type ChatId = u64;

/// A chat in the list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed {
  pub id: ChatId,
  /// The project's folder, as the runner writes it.
  pub project: String,
  /// One line of 200 characters at most, whoever has written it. Empty until somebody has said something in words: a chat
  /// that begins with only a picture gets its title from the next message.
  pub title: String,
  /// In milliseconds since 1970, like the next one.
  pub begun: u64,
  /// When something was last said or done in it. Whoever follows the list is told of it when a turn begins and when it ends.
  pub changed: u64,
  pub put_away: bool,
  /// How much an agent may do in it without asking.
  pub mode: Mode,
  pub now: Now,
  /// How its last turn ended. While the next one runs, this is still about the one before it. `None` if no turn has ended
  /// yet.
  pub ended: Option<Outcome>,
}

/// How a turn ended, for the list. [`What::Ended`] says more about it.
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

/// What goes on in a chat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Now {
  #[default]
  Idle,
  /// An agent or a helper works.
  Working,
  /// The person was asked something and has not answered yet.
  Waiting,
}

/// What the person says.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
  pub text: String,
  #[serde(default)]
  pub images: Vec<Image>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
  /// How far the chat has come with this entry. Each counts one, and a piece of text counts its bytes: so whoever asks for
  /// what comes after a number gets exactly the rest, also of a text whose pieces were joined meanwhile.
  ///
  /// Numbers always grow, and none is given twice, not even that of an entry which a crash took before it was saved. After
  /// a start of the runner a chat therefore leaves many out.
  pub number: u64,
  /// In milliseconds since 1970.
  pub at: u64,
  pub what: What,
  /// Those of a message or of a tool's answer, whose own `images` are empty here.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub pictures: Vec<Picture>,
}

/// What somebody gets who follows a chat.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Next {
  /// At least one.
  Entries(Vec<Entry>),
  /// The runner crashed before it had saved all that it had shown. The chat has nothing of what was shown behind this
  /// number, so it is to be taken away. The entries go on from there.
  Back(u64),
}

/// A picture is asked for when it is to be seen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picture {
  /// Within its chat. The same picture has the same name.
  pub name: String,
  /// `image/png`
  pub media_type: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
  /// The person said it.
  Said(String),
  /// A turn begins. Without a message before it, it tries the last one again.
  Begun(Begun),
  Step(Step),
  /// Can still come after the end of the turn, if that was stopped.
  Helped(Helped),
  /// A call has changed files. It comes before the result of the call, and mostly after its step. But the steps of a helper
  /// take another way, and a program can be late to tell us what it calls. If the turn was stopped, it can still come after
  /// the end.
  Changed(Changed),
  /// Waits for an answer until an entry with the number of this one says that it has one or is withdrawn. Like a change it
  /// can come before the step of the call that it is about.
  Asked {
    who: Who,
    question: Question,
  },
  Answered {
    question: u64,
    reply: Reply,
  },
  /// Nobody waits for the answer any more.
  Withdrawn {
    question: u64,
  },
  /// The turn is over.
  Ended(Ended),
}

/// What one call has done to files.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changed {
  /// The [`ToolCall::id`](crate::turn::ToolCall::id) of the call. If it could not be found out which step of its agent the
  /// call is, a number that no step has.
  pub call: String,
  /// At least one.
  pub files: Vec<Edited>,
}

/// Who works on a turn, or as a helper.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Begun {
  /// As the person knows it: `Claude Code`.
  pub agent: String,
  /// Which one of its accounts.
  pub account: String,
  /// `None` is the agent's own default.
  pub model: Option<String>,
  pub effort: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Question {
  /// May this call run?
  Approval(Approval),
  Choices(Vec<Choice>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
  /// To an approval.
  Decision(Decision),
  /// To choices, one for each, in their order.
  Picked(Vec<Picked>),
  /// To either: closed without an answer. It means no.
  Dropped,
}
