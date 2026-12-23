//! What happens during a turn, the same for every agent.

use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::chat::Begun;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
  /// The next piece of the answer. Pieces are joined as they are, so an agent that says two whole messages without a
  /// tool call between them begins the second one with an empty line.
  Text(String),
  /// The agent wants a tool. Its name is ours, `read_file`, whatever the agent calls it.
  ToolCall(ToolCall),
  /// What came back, for the call with this `id`. The calls of one turn have different ids.
  ToolResult { id: String, answer: ToolAnswer },
  /// How many tokens the agent's conversation has by now: all that it sent with its last request, and what came back. Sent
  /// whenever an agent that knows it learns a new number, so it can come between two pieces of a text.
  Context(u64),
  /// Sent once, before the end, by an agent that knows it.
  Usage(Usage),
  /// The name that the agent has for this conversation, to go on with it in the next turn. Sent once, as soon as the
  /// agent can go on from it and has in it what it was told for this turn.
  Session(String),
  /// The model has not answered, and is asked once more. That counts until the next step. It is for whoever looks on: nobody
  /// who is told what happened in the chat hears of it.
  Retry {
    /// Which try comes next. The one that failed first was number 1.
    attempt: u32,
    /// How many there can be, if the agent says so.
    #[serde(default)]
    of: Option<u32>,
    /// When, in milliseconds since 1970. An agent that does not say it does it at once or in a few seconds, and then this is
    /// when it said that it does.
    at: u64,
  },
}

/// The tokens of a whole turn, all its requests to the model added up.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
  /// Everything sent, also what the model still had in its cache.
  pub input: u64,
  pub cached_input: u64,
  pub output: u64,
  /// How much fits into the model's context, if the agent says so.
  #[serde(default)]
  pub context_window: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
  /// Joins the call and its answer. Whoever makes the call chooses it.
  pub id: String,
  pub tool: String,
  pub arguments: Value,
}

/// What the model reads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolAnswer {
  pub text: String,
  /// Shown to the model behind the text, if it can see.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub images: Vec<Image>,
  /// The call was refused or failed. The text then says what to do instead.
  pub failed: bool,
}

impl ToolAnswer {
  pub fn ok(text: impl Into<String>) -> Self {
    Self {
      text: text.into(),
      images: Vec::new(),
      failed: false,
    }
  }

  pub fn failed(text: impl Into<String>) -> Self {
    Self {
      text: text.into(),
      images: Vec::new(),
      failed: true,
    }
  }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Image {
  /// `image/png`, `image/jpeg`, `image/gif` or `image/webp`: what every model that sees can take.
  pub media_type: String,
  #[serde(with = "as_base64")]
  pub bytes: Arc<[u8]>,
}

impl fmt::Debug for Image {
  fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
    write!(out, "Image({}, {} bytes)", self.media_type, self.bytes.len())
  }
}

mod as_base64 {
  use std::sync::Arc;

  use base64::Engine;
  use base64::prelude::BASE64_STANDARD;
  use serde::de::Error;
  use serde::{Deserialize, Deserializer, Serializer};

  pub fn serialize<S: Serializer>(bytes: &Arc<[u8]>, to: S) -> Result<S::Ok, S::Error> {
    to.serialize_str(&BASE64_STANDARD.encode(bytes))
  }

  pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Arc<[u8]>, D::Error> {
    let text = String::deserialize(from)?;
    BASE64_STANDARD.decode(text).map(Into::into).map_err(D::Error::custom)
  }
}

/// What an agent does that works for another one, for the chat that it is part of.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Helped {
  /// Of the helper, counted within its chat.
  pub helper: u32,
  pub what: HelperNews,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HelperNews {
  /// Also when a helper that was done gets something more to do.
  Begun {
    by: Begun,
    /// What the person knows it by, one or two words for its task: `tests`. It stays the same when the helper goes on. Made
    /// of what is [`seen`](crate::visible::seen), so it can be shown as it is.
    name: String,
    /// All that it was told.
    task: String,
    /// The [`ToolCall::id`] of the call that handed it the task.
    call: String,
  },
  Step(Step),
  Ended(Ended),
}

/// How a turn ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ended {
  Done,
  Failed(Failure),
  /// By the person.
  Stopped,
  /// The runner itself ended in the middle. The next one writes this down before it does anything else with the chats.
  Interrupted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
  pub kind: FailureKind,
  /// The whole of it, for the person.
  pub sentence: String,
}

/// One for each thing that the window offers something else for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
  NotInstalled,
  SignedOut,
  KeyRefused,
  AtLimit {
    /// When the account can be used again, in milliseconds since 1970, if the agent says so.
    until: Option<u64>,
  },
  /// The agent no longer has this conversation. A new one can be begun with what was said before.
  SessionLost,
  /// This picture of a message cannot be sent, by its place in [`Message::images`](crate::chat::Message::images), counted
  /// from 0. Only a message is refused for that, and no turn fails of it.
  Picture(usize),
  Other,
}
