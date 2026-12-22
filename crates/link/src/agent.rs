//! What is known of an account.

use serde::{Deserialize, Serialize};

/// How an account that can be used is known.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Standing {
  /// Who is signed in, for the person to tell their accounts apart.
  pub name: Option<String>,
  /// The plan it is on, as its maker calls it.
  pub plan: Option<String>,
  /// Of the program that is installed: `2.1.312`. An API has none.
  #[serde(default)]
  pub version: Option<String>,
}

/// An account that has used up what its plan or its balance gives.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limit {
  /// By its id.
  pub account: String,
  /// If only this model is used up and the others still work: its name, as the agent says it, such as `Opus`.
  pub model: Option<String>,
  /// When it can be used again, in milliseconds since 1970, if the agent said so.
  pub until: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model {
  /// What a turn takes.
  pub id: String,
  /// For the person.
  pub name: String,
  /// How long it can think, in the words of its maker, from little to much. Empty if there is nothing to choose.
  #[serde(default)]
  pub efforts: Vec<String>,
  /// How much fits into its context, in tokens.
  #[serde(default)]
  pub context_window: Option<u64>,
}
