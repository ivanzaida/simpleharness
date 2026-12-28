use serde::{Deserialize, Serialize};

use crate::chat::Picture;
use crate::question::ProposedPlan;
use crate::turn::Usage;

/// What every agent of a chat goes on from. It says what was before its own entry, and what comes after that is told word
/// for word.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
  /// By the person, the oldest first.
  #[serde(default)]
  pub said: Vec<SaidBefore>,
  /// How many older messages are only in the chat, because all of them together are too long.
  #[serde(default)]
  pub left_out: usize,
  /// The last one that the person has approved.
  #[serde(default)]
  pub plan: Option<ProposedPlan>,
  /// Until it is reached.
  #[serde(default)]
  pub goal: Option<String>,
  #[serde(default)]
  pub changed_files: Vec<String>,
  #[serde(default)]
  pub background: Vec<Background>,
  #[serde(default)]
  pub written: Written,
  /// What writing it has cost the account that has done so.
  #[serde(default)]
  pub usage: Option<Usage>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaidBefore {
  /// That of its entry.
  pub number: u64,
  pub text: String,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub pictures: Vec<Picture>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Background {
  Task { id: u32, command: String },
  Helper { id: u32, name: String, agent: String },
}

/// By an agent, in Markdown. Each can be empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Written {
  #[serde(default)]
  pub decided: String,
  #[serde(default)]
  pub did_not_work: String,
  #[serde(default)]
  pub found_out: String,
  #[serde(default)]
  pub stands: String,
}
