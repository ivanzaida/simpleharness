use serde::{Deserialize, Serialize};

use crate::scripts::Script;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Who {
  pub agent: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub helper_of: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub helper: Option<u32>,
  /// For a command the person started, `agent` is `/` and its name.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub script: Option<Script>,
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
  pub plan: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanReply {
  /// `allow_edits` sets a chat in [`Mode::Read`](crate::approval::Mode::Read) to `Write`. In any other mode it changes
  /// nothing.
  Start {
    allow_edits: bool,
  },
  SendBack {
    different: String,
  },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedInPage {
  /// By it the window finds the [`Does::Ask`](crate::pages::Does::Ask) and its page. No other window has such a call.
  pub call: u64,
  /// As in `https://example.com`.
  pub site: String,
  pub words: String,
}
