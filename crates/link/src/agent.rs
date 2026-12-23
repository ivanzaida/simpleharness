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
  /// `None` if the whole account is used up and not only one model.
  pub model: Option<String>,
  /// In milliseconds since 1970.
  pub until: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model {
  pub id: String,
  pub name: String,
  #[serde(default)]
  pub efforts: Vec<String>,
  #[serde(default)]
  pub context_window: Option<u64>,
}
