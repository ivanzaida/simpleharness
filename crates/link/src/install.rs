use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Program {
  ClaudeCode,
  Codex,
}

/// It names no command: whoever is asked takes its own, so that nothing else can be run by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Install {
  pub program: Program,
  /// Of one that is there already.
  pub is_update: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Command {
  /// As the person knows it, such as "PowerShell".
  pub shell: String,
  pub command: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Installed {
  pub has_worked: bool,
  /// It was given up after a long time.
  pub is_late: bool,
  /// The end of what the command has printed.
  pub output: String,
}

impl Program {
  pub fn maker(self) -> &'static str {
    match self {
      Self::ClaudeCode => "Anthropic",
      Self::Codex => "OpenAI",
    }
  }
}

impl Install {
  /// On this computer.
  pub fn command(self) -> Command {
    let command = match (self.program, self.is_update) {
      (Program::ClaudeCode, true) => "claude update",
      (Program::Codex, true) => "codex update",
      (Program::ClaudeCode, false) if cfg!(windows) => "irm https://claude.ai/install.ps1 | iex",
      (Program::ClaudeCode, false) => "curl -fsSL https://claude.ai/install.sh | bash",
      (Program::Codex, false) if cfg!(windows) => "irm https://chatgpt.com/codex/install.ps1 | iex",
      (Program::Codex, false) => "curl -fsSL https://chatgpt.com/codex/install.sh | sh",
    };
    Command {
      shell: if cfg!(windows) { "PowerShell" } else { "Terminal" }.to_owned(),
      command: command.to_owned(),
    }
  }
}
