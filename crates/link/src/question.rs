use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Who {
  pub agent: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub helper_of: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub helper: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
  pub question: String,
  pub options: Vec<ChoiceOption>,
  #[serde(default)]
  pub several: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChoiceOption {
  pub label: String,
  #[serde(default)]
  pub description: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picked {
  pub labels: Vec<String>,
  #[serde(default)]
  pub words: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedPlan {
  pub title: String,
  /// In Markdown.
  pub plan: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanReply {
  /// `allow_edits` sets a chat in [`Mode::Read`](crate::approval::Mode::Read) to `Write`. In any other mode it changes
  /// nothing.
  Start { allow_edits: bool },
  /// With what should be different.
  SendBack(String),
}
