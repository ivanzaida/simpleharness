//! Questions of an agent to the person.

use serde::{Deserialize, Serialize};

/// Who is asking, or calling a tool.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Who {
  /// As the person knows it: `DeepSeek`.
  pub agent: String,
  /// The agent that handed it the work, if it is a helper.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub helper_of: Option<String>,
  /// And its number in the chat.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub helper: Option<u32>,
}

/// A question with answers to choose from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
  pub question: String,
  pub options: Vec<ChoiceOption>,
  /// More than one of them can be taken.
  #[serde(default)]
  pub several: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChoiceOption {
  pub label: String,
  /// What it means to take this one.
  #[serde(default)]
  pub description: String,
}

/// What the person answered to one [`Choice`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picked {
  /// The labels of the options taken.
  pub labels: Vec<String>,
  /// What they wrote themselves, in place of the options or beside them.
  #[serde(default)]
  pub words: Option<String>,
}
