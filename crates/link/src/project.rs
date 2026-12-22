//! What there is to see of a project's folder.

use serde::{Deserialize, Serialize};

use crate::turn::Image;

/// What the agents find in a project, as it is at this moment.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Surroundings {
  /// The branch of Git that is checked out, or the beginning of the commit if it is none. `None` without a repository, and
  /// where it cannot be told.
  pub branch: Option<String>,
  /// The files with instructions that they get: the project's own first, then those of the folders above it, each followed
  /// by the files that it brings in. Each can be opened with [`Ask::File`](crate::messages::Ask::File).
  pub instructions: Vec<String>,
}

/// A file for the person to read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
  /// From the project's folder on, or whole if it is not in there.
  pub path: String,
  pub contents: Contents,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Contents {
  Text {
    text: String,
    /// So many bytes come after it that are too many to be shown.
    missing: u64,
  },
  Picture(Image),
  /// Neither of the two.
  Other {
    bytes: u64,
  },
}
