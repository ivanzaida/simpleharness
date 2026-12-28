use serde::{Deserialize, Serialize};

use crate::told::Told;

/// Its message begins with `/` and [`Self::name`], and the text has both.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Command {
  /// Refused without words behind it.
  Plan,
  Review,
  /// Never comes to be a message in the chat, but [`What::Compacts`](crate::chat::What::Compacts).
  Compact,
  /// Refused without words behind it. They are the condition of the [`Goal`](crate::goal::Goal) that begins with it, in the
  /// place of the one before.
  Goal,
  /// Both as in [`Offered`].
  Skill {
    name: String,
    file: String,
  },
  /// In JavaScript, and both as in [`Offered`]. No agent gets it: with it the runner begins a
  /// [run](crate::chat::What::Runs), also while an agent works.
  Script {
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
      Self::Goal => "goal",
      Self::Skill { name, .. } | Self::Script { name, .. } => name,
    }
  }

  /// `None` if the text does not begin with it.
  pub fn words<'a>(&self, text: &'a str) -> Option<&'a str> {
    let behind = text.trim_start().strip_prefix('/')?.strip_prefix(self.name())?;
    (behind.is_empty() || behind.starts_with(char::is_whitespace)).then(|| behind.trim())
  }
}

/// Name and description are often from somebody else: both are one line without anything that nobody could see.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offered {
  /// Can have capital letters and spaces, and be that of a command of ours. Two can have the same one, if one of them has a
  /// `why_not` or is a script.
  pub name: String,
  /// The first line of its text if it has none. Can be empty.
  pub description: String,
  pub whose: Whose,
  /// Whole, and as on the disk: put it through [`written_out`](crate::visible::written_out) before it is shown.
  pub file: String,
  /// They are not run, and the agent is told so.
  #[serde(default)]
  pub has_commands: bool,
  /// Then it goes with [`Command::Script`] and not with [`Command::Skill`].
  #[serde(default)]
  pub is_script: bool,
  /// What one writes behind the name, as `description` in the words of somebody else. Mostly empty.
  #[serde(default)]
  pub input: String,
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
