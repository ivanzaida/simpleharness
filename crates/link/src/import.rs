use serde::{Deserialize, Serialize};

use crate::told::Told;

/// No address in it has a query or a password, and nothing else a value of a server.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Importable {
  pub servers: Vec<Found>,
  /// Of each program whose files could not be read, why.
  pub unread: Vec<Told>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Found {
  /// Good for as long as this runner lives and the server stands in the files as it does now.
  pub id: String,
  pub name: String,
  /// Short, and empty if nothing of it can be read.
  pub place: String,
  pub origins: Vec<Origin>,
  #[serde(default)]
  pub signs_in_again: bool,
  #[serde(default)]
  pub hurdle: Option<Hurdle>,
}

impl Found {
  pub fn can_be_imported(&self) -> bool {
    matches!(self.hurdle, None | Some(Hurdle::SameName))
  }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Origin {
  pub program: Program,
  /// The name of its folder, if the server is for one project only.
  #[serde(default)]
  pub project: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Program {
  ClaudeCode,
  Codex,
  Dsh,
}

impl Program {
  pub const fn name(self) -> &'static str {
    match self {
      Self::ClaudeCode => "Claude Code",
      Self::Codex => "Codex",
      Self::Dsh => "dsh",
    }
  }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hurdle {
  /// It gets another name if it is imported.
  SameName,
  Kind,
  Unreadable,
  /// Its command or address needs this variable, which is not set.
  Needs(String),
}
