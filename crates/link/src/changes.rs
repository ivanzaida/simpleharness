//! Only what the tools for files have done is known, not what a command or a server does to files.

use serde::{Deserialize, Serialize};

use crate::question::Who;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edited {
  /// From the project's folder on, or whole if it is not in there. As on the disk, for `Ask::FileChange` wants it so:
  /// put it through [`written_out`](crate::visible::written_out) before it is shown.
  pub path: String,
  /// As on the disk as well.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub from: Option<String>,
  pub how: How,
  /// `None` if that is not known. If counting took too long, comparing the two texts takes a window just as long.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub lines: Option<Lines>,
  /// In the whole chat it is who did it last.
  pub who: Who,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
  New,
  Changed,
  Deleted,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lines {
  pub added: u64,
  pub removed: u64,
}
