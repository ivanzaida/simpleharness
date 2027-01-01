use serde::{Deserialize, Serialize};

/// As the system is to show it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notice {
  pub what: String,
  /// The chat and its project.
  pub of: String,
  pub words: Option<String>,
  /// The work stands still until the person does something.
  pub needs_person: bool,
}
