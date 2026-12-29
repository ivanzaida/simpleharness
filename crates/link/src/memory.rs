use serde::{Deserialize, Serialize};

use crate::chat::Picture;
use crate::commands::Command;
use crate::question::ProposedPlan;
use crate::turn::Usage;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
  #[serde(default)]
  pub said: Vec<SaidBefore>,
  #[serde(default)]
  pub left_out: usize,
  #[serde(default)]
  pub plan: Option<ProposedPlan>,
  /// `None` if the turn before the memory was done.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub about: Option<About>,
  /// By the app, and not yet to an agent.
  #[serde(default, skip_serializing_if = "String::is_empty")]
  pub still_to_tell: String,
  #[serde(default)]
  pub goal: Option<String>,
  #[serde(default)]
  pub changed_files: Vec<String>,
  #[serde(default)]
  pub background: Vec<Background>,
  #[serde(default)]
  pub written: Written,
  #[serde(default)]
  pub usage: Option<Usage>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaidBefore {
  pub number: u64,
  pub text: String,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub pictures: Vec<Picture>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub command: Option<Command>,
}

/// A turn that goes on from the memory, or is tried again after it, is told this once more.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct About {
  pub number: u64,
  #[serde(default, skip_serializing_if = "String::is_empty")]
  pub app_said: String,
  #[serde(default, skip_serializing_if = "String::is_empty")]
  pub said_first: String,
  /// With what a skill said when the turn began, for its file can be another one by now.
  #[serde(default, skip_serializing_if = "String::is_empty")]
  pub text: String,
  /// Only `/plan`, which says something else as soon as the plan has its yes.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub command: Option<Command>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub pictures: Vec<Picture>,
  /// The messages with which the turn has begun as well, the oldest first. The other fields are of the last one.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub before: Vec<SaidBefore>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Background {
  Task { id: u32, command: String },
  Helper { id: u32, name: String, agent: String },
}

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
