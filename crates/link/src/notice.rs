use serde::{Deserialize, Serialize};

use crate::chat::ChatId;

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

/// At another computer than the one of its chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownNotice {
  pub chat: ChatId,
  /// The chat has no two notices with the same one. 0 from a runner that does not know this yet.
  pub mark: u64,
}
