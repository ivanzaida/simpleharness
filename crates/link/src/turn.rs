use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::chat::Begun;
use crate::helper::{Stage, Stopper, Terms};
use crate::mail::Mail;
use crate::told::Told;
use crate::woken::OfTask;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
  /// Pieces are joined as they are, so an agent that says two whole messages without a tool call between them begins
  /// the second one with an empty line.
  Text(String),
  Thought(String),
  /// In bytes from the end of the text: the request broke off there, and the model says it anew. Between the text and this
  /// there can be answers to calls, but no call.
  TakenBack(u64),
  /// The name is ours, `read_file`, whatever the agent calls it.
  ToolCall(ToolCall),
  ToolResult {
    id: String,
    answer: ToolAnswer,
  },
  /// In tokens: what the agent sent with its last request, and what came back. Can come between two pieces of a text.
  Context(u64),
  Usage(Usage),
  /// Comes only when the agent can go on from it and has in it what it was told for this turn.
  Session(String),
  /// Counts until the next step.
  Retry {
    /// The one that comes next. The one that failed first was number 1.
    attempt: u32,
    #[serde(default)]
    of: Option<u32>,
    /// In milliseconds since 1970. If the agent does not say it, this is when it said that it tries again.
    at: u64,
  },
  /// The older part of its conversation, for itself: the chat keeps all.
  SumsUp(SumsUp),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SumsUp {
  /// Counts until the next step.
  Begun,
  Done,
  CameToNothing,
}

pub fn take_back(text: &mut String, still_to_take: &mut u64) {
  let all = text.len();
  let some = usize::try_from(*still_to_take).unwrap_or(usize::MAX).min(all);
  text.truncate(text.floor_char_boundary(all - some));
  *still_to_take -= some as u64;
}

/// All requests of the turn added up.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
  /// Includes `cached_input`.
  pub input: u64,
  pub cached_input: u64,
  pub output: u64,
  #[serde(default)]
  pub context_window: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
  /// The `call` of a task, a change or a helper is one of these. A later turn can have the same one again.
  pub id: String,
  pub tool: String,
  pub arguments: Value,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolAnswer {
  pub text: String,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub images: Vec<Image>,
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
  /// Only `image/png`, `image/jpeg`, `image/gif` or `image/webp`: every model that sees can take these.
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Helped {
  pub helper: u32,
  pub what: HelperNews,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HelperNews {
  /// Also when a helper that was done gets something more to do.
  Begun {
    by: Begun,
    /// Made of what is [`seen`](crate::visible::seen), so it can be shown as it is. No other helper of the chat has it.
    name: String,
    task: String,
    /// Empty if the person has let it go on.
    call: String,
    #[serde(default)]
    terms: Box<Terms>,
  },
  Stage(Stage),
  Step(Step),
  Woken(Vec<OfTask>),
  /// What its agent has written to it, once it gets that.
  Read(Vec<Mail>),
  /// Right before [`Ended::Stopped`], unless it was the person.
  StoppedBy(Stopper),
  Ended(Ended),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ended {
  Done,
  Failed(Failure),
  Stopped,
  /// The runner itself ended in the middle. The next one writes this down.
  Interrupted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
  pub kind: FailureKind,
  #[serde(flatten)]
  pub told: Told,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
  NotInstalled,
  SignedOut,
  KeyRefused,
  AtLimit {
    /// In milliseconds since 1970.
    until: Option<u64>,
  },
  SessionLost,
  /// By its place in [`Message::images`](crate::chat::Message::images), counted from 0. Only a message is refused for
  /// that, and no turn fails of it.
  Picture(usize),
  Other,
}
