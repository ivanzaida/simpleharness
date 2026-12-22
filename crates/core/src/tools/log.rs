//! The log of every tool call: one line of JSON each.

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// One line of the log.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
  /// When the call was answered, in milliseconds since 1970.
  pub time: u64,
  pub agent: String,
  pub tool: String,
  pub arguments: Value,
  /// The beginning of what the model was told.
  pub answer: String,
  pub failed: bool,
  /// What the call did to a file, if it did.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub change: Option<Change>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
  /// From the workspace, with `/` between the parts and the letter case of the disk.
  pub path: String,
  /// The [`hash`] of the file. `None` where there was none.
  pub before: Option<String>,
  pub after: Option<String>,
}

/// SHA-256 as 64 small hexadecimal digits.
pub fn hash(bytes: &[u8]) -> String {
  Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Where the records go.
pub struct ToolLog {}

impl ToolLog {
  /// Continues the file, or begins it.
  pub fn open(_path: &Path) -> io::Result<Self> {
    Ok(Self {})
  }
}
