use serde::{Deserialize, Serialize};

use crate::told::Told;

/// Its message begins with `/` and [`Self::name`], and the text has both.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Command {
  /// In this turn the agent can only read until the person says yes to a plan, whatever the mode of the chat is. It is refused
  /// without words behind it.
  Plan,
  Review,
  /// Never comes to be a message in the chat, but [`What::Compacts`](crate::chat::What::Compacts). The words behind it say what
  /// has to be kept.
  Compact,
  /// Both as in [`Offered`].
  Skill {
    name: String,
    file: String,
  },
}

impl Command {
  pub fn name(&self) -> &str {
    match self {
      Self::Plan => "plan",
      Self::Review => "review",
      Self::Compact => "compact",
      Self::Skill { name, .. } => name,
    }
  }

  /// What stands behind it. `None` if the text does not begin with it.
  pub fn words<'a>(&self, text: &'a str) -> Option<&'a str> {
    let behind = text.trim_start().strip_prefix('/')?.strip_prefix(self.name())?;
    (behind.is_empty() || behind.starts_with(char::is_whitespace)).then(|| behind.trim())
  }
}

/// A skill, or a file in `.claude/commands`. Name and description are often from somebody else: both are one line without
/// anything that nobody could see.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offered {
  /// Can have capital letters and spaces, and be that of a command of ours. Two can have the same one, if one of them has a
  /// `why_not`.
  pub name: String,
  /// The first line of its text if it has none. Can be empty.
  pub description: String,
  pub whose: Whose,
  /// Whole, and as on the disk: put it through [`written_out`](crate::visible::written_out) before it is shown.
  pub file: String,
  /// It wants the output of commands in its text. They are not run, and the agent is told so.
  #[serde(default)]
  pub has_commands: bool,
  /// Then it cannot be picked. It can also stand within another sentence, for it begins small and has no full stop.
  #[serde(default)]
  pub why_not: Option<Told>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Whose {
  Project,
  /// Of this folder above the project, in the same repository.
  Above(String),
  Person,
}
