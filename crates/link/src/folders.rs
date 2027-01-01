use serde::{Deserialize, Serialize};

use crate::told::Told;

/// Nothing here says that a file is there. Names are as on the disk: put them through
/// [`written_out`](crate::visible::written_out) before they are shown.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folders {
  /// As the disk spells it, or as it was asked for if it cannot be opened.
  pub path: String,
  /// `None` for a whole drive.
  pub above: Option<String>,
  pub places: Places,
  pub inside: Inside,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Places {
  pub home: Option<String>,
  /// The desktop and the like. Nobody has looked whether they are there.
  pub own: Vec<String>,
  pub drives: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Inside {
  Folders {
    all: Vec<Subfolder>,
    /// Those after the last one of `all`.
    left_out: usize,
  },
  NotOpened(Told),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Subfolder {
  pub name: String,
  pub has_git: bool,
  pub is_project: bool,
  pub is_link: bool,
}

/// Both are of the same computer, which need not be this one.
pub fn join(path: &str, name: &str) -> String {
  let separator = if path.starts_with('/') { '/' } else { '\\' };
  match path.ends_with(separator) {
    true => format!("{path}{name}"),
    false => format!("{path}{separator}{name}"),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn folder_is_joined_as_its_own_computer_writes_it() {
    for (path, whole) in [
      ("/", "/code"),
      ("/Users/kim", "/Users/kim/code"),
      (r"C:\", r"C:\code"),
      (r"C:\Users\kim", r"C:\Users\kim\code"),
      (r"\\mini\team", r"\\mini\team\code"),
    ] {
      assert_eq!(join(path, "code"), whole);
    }
  }
}
