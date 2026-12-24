use serde::{Deserialize, Serialize};

use crate::turn::Image;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
  /// As the disk spells it, which can differ from what was asked for.
  pub path: String,
  pub kind: FolderKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderKind {
  Ordinary,
  Drive,
  Home,
  AroundHome,
}

/// The texts are as on the disk: put them through [`written_out`](crate::visible::written_out) before they are shown.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Surroundings {
  /// The beginning of the commit if no branch is checked out. `None` also where it cannot be told.
  pub branch: Option<String>,
  /// The project's own first, then those of the folders above it, each followed by the files that it brings in.
  pub instructions: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Named {
  /// From the project's folder on, or whole if it is not in there. As on the disk: put it through
  /// [`written_out`](crate::visible::written_out) before it is shown.
  pub path: String,
  pub is_folder: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Found {
  /// The best match first.
  pub files: Vec<Named>,
  /// Asked again, the answer can be another one.
  pub is_reading: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
  /// From the project's folder on, or whole if it is not in there. As on the disk: put it through
  /// [`written_out`](crate::visible::written_out) before it is shown.
  pub path: String,
  pub contents: Contents,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Contents {
  Text {
    text: String,
    /// Bytes at the end that are too many to be shown.
    missing: u64,
  },
  Picture(Image),
  Other {
    bytes: u64,
  },
}
