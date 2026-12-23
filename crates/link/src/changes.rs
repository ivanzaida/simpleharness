//! What agents have done to files in a chat.
//!
//! Only what they did with the tools that change files is known. What a command or a server does to files is not in here.

use serde::{Deserialize, Serialize};

use crate::question::Who;

/// What became of a file: by one call, or in the whole chat until now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edited {
  /// From the project's folder on, or whole if it is not in there. It is as on the disk, for
  /// [`Ask::FileChange`](crate::messages::Ask::FileChange) wants it letter for letter. What is shown of it has to go through
  /// [`written_out`](crate::visible::written_out) first.
  pub path: String,
  /// Where it was before, if it was moved. As on the disk as well: [`written_out`](crate::visible::written_out) before it is
  /// shown.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub from: Option<String>,
  pub how: How,
  /// `None` if that is not known, for the file is too large, its text is not kept, or it took too long to count them. In
  /// the last case both texts are there all the same, whole, and to compare them can take a window just as long.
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
