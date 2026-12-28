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
