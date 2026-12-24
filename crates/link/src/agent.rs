use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Standing {
  pub name: Option<String>,
  pub plan: Option<String>,
  #[serde(default)]
  pub version: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limit {
  pub account: String,
  /// `None` if the whole account is used up. Else a name as the agent says it, such as `Opus`, and not a [`Model::id`].
  pub model: Option<String>,
  /// Each [`Model::id`] that has met it, for the name does not always tell: `default` can be `Opus`.
  #[serde(default)]
  pub ran_as: Vec<String>,
  /// In milliseconds since 1970.
  pub until: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model {
  pub id: String,
  pub name: String,
  /// From little to much.
  #[serde(default)]
  pub efforts: Vec<String>,
  #[serde(default)]
  pub context_window: Option<u64>,
  /// What [`Limit::model`] calls it, if the agent says so.
  #[serde(default)]
  pub limited_as: Option<String>,
}
