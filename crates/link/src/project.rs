//! What there is to see of a project's folder.

use serde::{Deserialize, Serialize};

use crate::turn::Image;

/// A folder, before the person makes it a project or trusts it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
  /// As the disk spells it, and as a project has it.
  pub path: String,
  pub kind: FolderKind,
}

/// How much is in a folder. Of the last two the person is told what it means to give them to an agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderKind {
  Ordinary,
  /// All of a drive or of a share.
  Drive,
  /// The person's own folder, or one that it is in.
  Home,
}

/// What the agents find in a project, as it is at this moment.
///
/// The branch and the paths are as they are on the disk. What is shown of them has to go through
/// [`written_out`](crate::visible::written_out) first.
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
  /// From the project's folder on, or whole if it is not in there. It is as on the disk, and has to go through
  /// [`written_out`](crate::visible::written_out) before it is shown.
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
