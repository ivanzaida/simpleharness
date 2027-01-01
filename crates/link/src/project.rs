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

/// As from a repository: put both texts through [`written_out`](crate::visible::written_out) before they are shown.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origin {
  /// Such as `github.com/kim/app`, the same for every way to write it, and without a name, a password or a token.
  pub address: String,
  /// Where in the repository the project lies, with `/` on every computer, and empty at its top.
  #[serde(default)]
  pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnComputer<C> {
  pub computer: C,
  pub folder: String,
  pub origin: Option<Origin>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OneProject<C> {
  /// As on the disk: put it through [`written_out`](crate::visible::written_out) before it is shown.
  pub name: String,
  /// Never empty, and never two of one computer.
  pub places: Vec<OnComputer<C>>,
}

/// Each stands where the first of its places stood, and so do the places in it. Where a computer has several folders of a
/// repository, those of the same name go together before the others.
pub fn as_one<C: PartialEq>(projects: impl IntoIterator<Item = OnComputer<C>>) -> Vec<OneProject<C>> {
  let mut groups: Vec<Vec<_>> = projects.into_iter().enumerate().map(|project| vec![project]).collect();
  for needs_same_name in [true, false] {
    let mut joined: Vec<Vec<(usize, OnComputer<C>)>> = Vec::new();
    for group in groups {
      let fits = |other: &&mut Vec<(usize, OnComputer<C>)>| {
        let ((_, one), (_, first)) = (&group[0], &other[0]);
        let has_computer = |computer: &C| other.iter().any(|(_, place)| place.computer == *computer);
        one.origin.is_some()
          && one.origin == first.origin
          && (!needs_same_name || name_of(&one.folder) == name_of(&first.folder))
          && !group.iter().any(|(_, place)| has_computer(&place.computer))
      };
      match joined.iter_mut().find(fits) {
        Some(other) => other.extend(group),
        None => joined.push(group),
      }
    }
    groups = joined;
  }
  let projects = groups.into_iter().map(|mut places| {
    places.sort_by_key(|(at, _)| *at);
    let places: Vec<_> = places.into_iter().map(|(_, place)| place).collect();
    OneProject {
      name: name_of_all(&places).to_owned(),
      places,
    }
  });
  projects.collect()
}

fn name_of_all<C>(places: &[OnComputer<C>]) -> &str {
  let name = name_of(&places[0].folder);
  match &places[0].origin {
    Some(origin) if places.iter().any(|place| name_of(&place.folder) != name) => name_of(&origin.address),
    _ => name,
  }
}

/// The last name in a path of any system.
pub fn name_of(path: &str) -> &str {
  let mut parts = path.split(['\\', '/']);
  parts.rfind(|part| !part.is_empty()).unwrap_or(path)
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
  pub files: Vec<Named>,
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
