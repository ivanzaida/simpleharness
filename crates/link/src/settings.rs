//! What the person can set. The runner keeps it; the window shows it and says what to change.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::approval::Mode;
use crate::server::Server;

/// Everything that is set. A secret is in here only by the name under which the runner's store of keys has it: the window
/// can say that it is there, and nobody can say what it is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
  pub general: General,
  /// Those of all agents. A new chat begins with the first of all if nothing else is set, and a helper uses the first of
  /// its agent.
  pub accounts: Vec<Account>,
  pub servers: Vec<Server>,
  pub projects: Vec<Project>,
}

impl Settings {
  pub fn account(&self, id: &str) -> Option<&Account> {
    self.accounts.iter().find(|account| account.id == id)
  }

  pub fn server(&self, name: &str) -> Option<&Server> {
    self.servers.iter().find(|server| server.name == name)
  }

  pub fn project(&self, folder: &str) -> Option<&Project> {
    self.projects.iter().find(|project| project.folder == folder)
  }

  /// What a new chat in this project begins with: what is set for the project, or else for all.
  pub fn beginning(&self, project: &str) -> Beginning<'_> {
    let own = self.project(project);
    let account = |id: &Option<String>| self.account(id.as_deref()?);
    Beginning {
      account: own
        .and_then(|own| account(&own.start_with))
        .or_else(|| account(&self.general.start_with))
        .or(self.accounts.first()),
      mode: own.and_then(|own| own.mode).unwrap_or(self.general.mode),
    }
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Beginning<'a> {
  /// `None` only if there is no account at all.
  pub account: Option<&'a Account>,
  pub mode: Mode,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
  /// The account that new chats begin with, by its id. Without one it is the first.
  pub start_with: Option<String>,
  /// The mode that new chats begin with.
  pub mode: Mode,
  pub theme: Theme,
  /// Whether an agent may hand work to another.
  pub delegation: bool,
}

impl Default for General {
  fn default() -> Self {
    Self {
      start_with: None,
      mode: Mode::default(),
      theme: Theme::default(),
      delegation: true,
    }
  }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
  #[default]
  Dark,
  Light,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
  /// Made by the runner. It stays the same for as long as there is the account, and no other ever gets it.
  pub id: String,
  /// As the person calls it: `Work`.
  pub name: String,
  pub agent: AgentKind,
  /// The name under which the runner's store of keys has the key of an API. An API on this computer may want none.
  #[serde(default)]
  pub key: Option<String>,
  /// What a chat with this account begins with. Without one the agent takes its own default.
  #[serde(default)]
  pub model: Option<String>,
  #[serde(default)]
  pub effort: Option<String>,
}

/// Whose account it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
  ClaudeCode {
    /// The runner makes a folder for this account alone. Otherwise it is the sign-in that is on the computer already.
    own_folder: bool,
  },
  Codex {
    own_folder: bool,
  },
  /// An API that works like OpenAI's chat completions. All accounts of the same name have the rest in common.
  Api {
    /// As the person calls it: `DeepSeek`.
    name: String,
    /// What comes before `/chat/completions`.
    address: Url,
    /// Whether its models can see pictures.
    images: bool,
  },
}

impl AgentKind {
  /// For the person. No two agents have the same.
  pub fn name(&self) -> &str {
    match self {
      Self::ClaudeCode { .. } => "Claude Code",
      Self::Codex { .. } => "Codex",
      Self::Api { name, .. } => name,
    }
  }

  /// Whether the runner has made a folder for it.
  pub fn has_own_folder(&self) -> bool {
    matches!(
      self,
      Self::ClaudeCode { own_folder: true } | Self::Codex { own_folder: true }
    )
  }
}

/// The one API that the app knows by itself, so it is shown among the agents before anybody has added it. Which of its models
/// can see pictures only the runner knows, whatever is said here.
pub fn deepseek() -> AgentKind {
  AgentKind::Api {
    name: "DeepSeek".into(),
    address: Url::parse("https://api.deepseek.com").expect("it is an address"),
    images: false,
  }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
  /// The whole path, as the runner spells it. It names the project, and no two have the same.
  pub folder: String,
  /// Folders elsewhere that agents use like the project's own.
  pub trusted: Vec<String>,
  /// What new chats in this project begin with. Without one it is the same as for all.
  pub start_with: Option<String>,
  pub mode: Option<Mode>,
}

impl Project {
  /// For the person: `ferry-times`.
  pub fn name(&self) -> &str {
    let mut parts = self.folder.split(['\\', '/']);
    parts.rfind(|part| !part.is_empty()).unwrap_or(&self.folder)
  }
}

/// One thing to change. An account goes by its id, a server by its name and a project by its folder.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
  /// The account that new chats begin with, or the first if there is none.
  StartWith(Option<String>),
  Mode(Mode),
  Theme(Theme),
  Delegation(bool),

  AddAccount(NewAccount),
  RenameAccount {
    account: String,
    name: String,
  },
  /// What a chat with this account begins with.
  AccountModel {
    account: String,
    model: Option<String>,
    effort: Option<String>,
  },
  /// Replaces the key of an API's account, or takes it away.
  AccountKey {
    account: String,
    key: Option<Typed>,
  },
  /// Puts it at this place among the accounts of its agent, counted from 0.
  MoveAccount {
    account: String,
    to: usize,
  },
  /// Its key or its own folder goes with it.
  RemoveAccount(String),
  /// For all accounts of the API with this name. Refused for another site while one of them has a key, which would then go
  /// there.
  Api {
    name: String,
    address: Url,
    images: bool,
  },

  AddServer(ServerForm),
  /// Everything about it, its name too.
  ChangeServer {
    server: String,
    form: ServerForm,
  },
  SwitchServer {
    server: String,
    on: bool,
  },
  /// Its locked values and its sign-in go with it.
  RemoveServer(String),

  AddProject(String),
  /// Only from the settings: the folder stays, and so do its chats, which are there again when it is added again. What runs
  /// in them is stopped, for nobody would see it.
  RemoveProject(String),
  Trust {
    project: String,
    folder: String,
  },
  Distrust {
    project: String,
    folder: String,
  },
  ProjectStartWith {
    project: String,
    account: Option<String>,
  },
  ProjectMode {
    project: String,
    mode: Option<Mode>,
  },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NewAccount {
  pub name: String,
  pub agent: AgentKind,
  /// Only for an API.
  #[serde(default)]
  pub key: Option<Typed>,
  #[serde(default)]
  pub model: Option<String>,
  #[serde(default)]
  pub effort: Option<String>,
}

/// A server as the person has filled it in.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ServerForm {
  /// A locked value in it is either one that this server has already, by the name the window got, or a new one. A new one
  /// has any name the window likes, with the value itself in `typed`; the runner gives it another. For another site or
  /// another command all of them have to be typed in again.
  pub server: Server,
  #[serde(default)]
  pub typed: BTreeMap<String, Typed>,
}

/// A secret that the person has just typed, on its way to the runner. It does not show itself in `{:?}`, so it cannot slip
/// into a log together with the message that carries it.
#[derive(Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Typed(String);

impl Typed {
  pub fn new(value: impl Into<String>) -> Self {
    Self(value.into())
  }

  /// The value itself, for the one place that keeps it.
  pub fn reveal(&self) -> &str {
    &self.0
  }
}

impl fmt::Debug for Typed {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str("Typed")
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn account(id: &str) -> Account {
    Account {
      id: id.into(),
      name: id.into(),
      agent: AgentKind::Codex { own_folder: true },
      key: None,
      model: None,
      effort: None,
    }
  }

  #[test]
  fn settings_of_a_project_come_before_those_for_all() {
    let mut settings = Settings {
      accounts: vec![account("a"), account("b"), account("c")],
      projects: vec![Project {
        folder: r"E:\code\app".into(),
        ..Project::default()
      }],
      ..Settings::default()
    };
    let begins = |settings: &Settings, project: &str| {
      let begins = settings.beginning(project);
      (begins.account.map(|account| account.id.clone()), begins.mode)
    };
    let app = r"E:\code\app";
    assert_eq!(begins(&settings, app), (Some("a".into()), Mode::Write));
    settings.general.start_with = Some("b".into());
    settings.general.mode = Mode::Read;
    assert_eq!(begins(&settings, app), (Some("b".into()), Mode::Read));
    settings.projects[0].start_with = Some("c".into());
    settings.projects[0].mode = Some(Mode::Autopilot);
    assert_eq!(begins(&settings, app), (Some("c".into()), Mode::Autopilot));
    assert_eq!(begins(&settings, r"E:\code\other"), (Some("b".into()), Mode::Read));

    // An account that a newer version has set up may be one that this one cannot see.
    settings.projects[0].start_with = Some("unknown".into());
    assert_eq!(begins(&settings, app).0, Some("b".into()));
    assert_eq!(begins(&Settings::default(), app), (None, Mode::Write));
  }

  #[test]
  fn settings_name_a_project_like_its_folder() {
    for (folder, name) in [
      (r"E:\code\ferry-times", "ferry-times"),
      ("/home/me/ferry-times", "ferry-times"),
      (r"E:\", "E:"),
    ] {
      let project = Project {
        folder: folder.into(),
        ..Project::default()
      };
      assert_eq!(project.name(), name);
    }
  }

  #[test]
  fn settings_change_with_a_secret_arrives_and_does_not_show_it() {
    let change = Change::AccountKey {
      account: "a".into(),
      key: Some(Typed::new("sk-123")),
    };
    assert!(!format!("{change:?}").contains("sk-123"));
    let sent = serde_json::to_string(&change).unwrap();
    let Change::AccountKey { key: Some(key), .. } = serde_json::from_str(&sent).unwrap() else {
      panic!("{sent}")
    };
    assert_eq!(key.reveal(), "sk-123");
  }
}
