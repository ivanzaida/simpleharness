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
  /// As [`Model::id`], for `model` does not always tell: `default` can be `Opus`.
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
  /// `None` if the agent has not said it: the model can have a limit of its own all the same.
  #[serde(default)]
  pub limited_as: Option<String>,
  /// `None` if nobody knows.
  #[serde(default)]
  pub sees_pictures: Option<bool>,
}
