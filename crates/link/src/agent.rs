//! What is known of an account.

use serde::{Deserialize, Serialize};

/// How an account that can be used is known.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Standing {
  /// Who is signed in, for the person to tell their accounts apart.
  pub name: Option<String>,
  /// The plan it is on, as its maker calls it.
  pub plan: Option<String>,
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
