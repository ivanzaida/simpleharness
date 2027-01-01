use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::approval::Mode;
use crate::install::Program;
use crate::messages::With;
use crate::project::name_of;
use crate::server::Server;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
  pub general: General,
  /// Their order counts: a new chat begins with the first if nothing else is set, a helper with the first of its agent.
  pub accounts: Vec<Account>,
  pub servers: Vec<Server>,
  pub server_marks: BTreeMap<String, String>,
  pub projects: Vec<Project>,
  pub secrets: Vec<KeptSecret>,
}

impl Settings {
  pub fn account(&self, id: &str) -> Option<&Account> {
    self.accounts.iter().find(|account| account.id == id)
  }

  pub fn server(&self, name: &str) -> Option<&Server> {
    self.servers.iter().find(|server| server.name == name)
  }

  /// It goes along to another name of the server, and is a new one after each switch for all chats. So whoever kept it knows
  /// whether a switch of their own still counts.
  pub fn mark_of_server<'a>(&'a self, name: &'a str) -> &'a str {
    self.server_marks.get(name).map_or(name, String::as_str)
  }

  pub fn project(&self, folder: &str) -> Option<&Project> {
    self.projects.iter().find(|project| project.folder == folder)
  }

  pub fn last_account(&self, last: Option<&With>) -> Option<&Account> {
    last
      .and_then(|last| self.account(&last.account))
      .or(self.accounts.first())
  }

  /// Those of the project first. One of them goes before one of the same name for every project, which is left out here.
  pub fn secrets_of(&self, project: &str) -> Vec<&KeptSecret> {
    let (own, others): (Vec<_>, Vec<_>) = self
      .secrets
      .iter()
      .filter(|secret| secret.project.as_deref().is_none_or(|its| its == project))
      .partition(|secret| secret.project.is_some());
    let is_hidden = |secret: &&KeptSecret| own.iter().any(|own| is_same_variable(&own.name, &secret.name));
    let others: Vec<_> = others.into_iter().filter(|secret| !is_hidden(secret)).collect();
    own.into_iter().chain(others).collect()
  }

  pub fn beginning(&self, project: &str) -> Beginning<'_> {
    let own = self.project(project);
    let general = &self.general;
    let fixed = |id: &Option<String>| self.account(id.as_deref()?);
    let (account, last) = match own {
      Some(own) if own.start_with_last => (None, own.last.as_ref()),
      _ => match own.and_then(|own| fixed(&own.start_with)) {
        Some(account) => (Some(account), None),
        None if general.start_with_last => (None, general.last.as_ref()),
        None => (fixed(&general.start_with), None),
      },
    };
    let last = last.and_then(|last| Some((self.account(&last.account)?, last)));
    Beginning {
      account: account.or(last.map(|(account, _)| account)).or(self.accounts.first()),
      last: last.map(|(_, last)| last),
      mode: own.and_then(|own| own.mode).unwrap_or(self.general.mode),
    }
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Beginning<'a> {
  pub account: Option<&'a Account>,
  pub last: Option<&'a With>,
  pub mode: Mode,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
  pub start_with: Option<String>,
  pub start_with_last: bool,
  pub last: Option<With>,
  #[serde(default)]
  pub mode: Mode,
  pub theme: Theme,
  pub delegation: bool,
  /// Another account does it while this one cannot.
  pub search_with: Option<String>,
  pub notify: Notify,
  /// While it is off, nothing at all is sent to the place where updates come from.
  pub looks_for_updates: bool,
  pub suggest_next: bool,
  /// Whether agents may use the programs of the runner's computer.
  pub programs: bool,
  pub crash_reports: CrashReports,
}

impl Default for General {
  fn default() -> Self {
    Self {
      start_with: None,
      start_with_last: false,
      last: None,
      mode: Mode::Autopilot,
      theme: Theme::default(),
      delegation: true,
      search_with: None,
      notify: Notify::default(),
      looks_for_updates: true,
      suggest_next: true,
      programs: false,
      crash_reports: CrashReports::default(),
    }
  }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Notify {
  #[default]
  DoneOrNeeds,
  OnlyNeeds,
  Never,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrashReports {
  #[default]
  Ask,
  Always,
  Never,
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
  /// No other account ever gets it, not even after this one is removed.
  pub id: String,
  pub name: String,
  pub agent: AgentKind,
  /// Not the key, but the name under which the runner's store of keys has it.
  #[serde(default)]
  pub key: Option<String>,
  #[serde(default)]
  pub model: Option<String>,
  #[serde(default)]
  pub effort: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
  ClaudeCode {
    /// If false, it is the sign-in that is on the computer already.
    own_folder: bool,
  },
  Codex {
    own_folder: bool,
  },
  /// All accounts of the same name have the rest in common.
  Api {
    name: String,
    /// What comes before `/chat/completions`.
    address: Url,
    images: bool,
  },
}

/// Documentation often gives the address of one question to the API.
pub fn base_of_an_api(mut address: Url) -> Url {
  let path = address.path().trim_end_matches('/');
  let mut ends = ["/chat/completions", "/models"].into_iter();
  let base = ends.find_map(|end| path.strip_suffix(end)).unwrap_or(path);
  let base = base.trim_end_matches('/').to_owned();
  address.set_path(&base);
  address
}

impl AgentKind {
  pub fn name(&self) -> &str {
    match self {
      Self::ClaudeCode { .. } => "Claude Code",
      Self::Codex { .. } => "Codex",
      Self::Api { name, .. } => name,
    }
  }

  pub fn program(&self) -> Option<Program> {
    match self {
      Self::ClaudeCode { .. } => Some(Program::ClaudeCode),
      Self::Codex { .. } => Some(Program::Codex),
      Self::Api { .. } => None,
    }
  }

  pub fn can_search(&self) -> bool {
    matches!(self, Self::ClaudeCode { .. } | Self::Codex { .. })
  }

  pub fn has_own_folder(&self) -> bool {
    matches!(
      self,
      Self::ClaudeCode { own_folder: true } | Self::Codex { own_folder: true }
    )
  }
}

/// Which of its models can see pictures only the runner knows, whatever is said here.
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
  /// As the runner spells it: a project is found only by exactly this text.
  pub folder: String,
  pub trusted: Vec<String>,
  pub start_with: Option<String>,
  pub start_with_last: bool,
  pub last: Option<With>,
  pub mode: Option<Mode>,
  /// Where its last new chat was begun.
  pub in_worktree: bool,
}

impl Project {
  pub fn name(&self) -> &str {
    name_of(&self.folder)
  }
}

/// The variables `token` and `TOKEN` are one on Windows and two on a Mac.
pub fn is_same_variable(one: &str, other: &str) -> bool {
  match cfg!(windows) {
    true => one.eq_ignore_ascii_case(other),
    false => one == other,
  }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptSecret {
  /// It stays when the value is replaced, and one that is added again later under the same name gets another.
  pub id: String,
  /// Not the value, but the name under which the runner's store of keys has it.
  pub key: String,
  pub name: String,
  #[serde(default)]
  pub purpose: String,
  /// Its folder, or `None` if it can be used in every project.
  #[serde(default)]
  pub project: Option<String>,
  /// In milliseconds since 1970.
  #[serde(default)]
  pub used: Option<u64>,
}

/// In characters.
pub const SHORTEST_SECRET: usize = 6;

/// An account and a secret go by their id, a server by its name and a project by its folder.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
  StartWith(Option<String>),
  StartWithLast {
    project: Option<String>,
  },
  Mode(Mode),
  Theme(Theme),
  Delegation(bool),
  SuggestNext(bool),
  SearchWith(Option<String>),
  Notify(Notify),
  /// On counts from the next message on. Off counts at once: what an agent does in a program just then is ended.
  Programs(bool),
  LooksForUpdates(bool),
  CrashReports(CrashReports),

  AddAccount(NewAccount),
  RenameAccount {
    account: String,
    name: String,
  },
  AccountModel {
    account: String,
    model: Option<String>,
    effort: Option<String>,
  },
  /// Without a key the old one is taken away.
  AccountKey {
    account: String,
    key: Option<Typed>,
  },
  /// `to` is the place among the accounts of its agent, counted from 0.
  MoveAccount {
    account: String,
    to: usize,
  },
  /// Its key or its own folder goes with it.
  RemoveAccount(String),
  /// Refused for another site while an account has a key, which would then go there.
  Api {
    name: String,
    address: Url,
    images: bool,
  },

  AddServer(ServerForm),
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
  /// The folder and its chats stay, but what runs in them is stopped, for nobody would see it. Its secrets go with it.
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
  /// The runner does this by itself with each new chat.
  ProjectInWorktree {
    project: String,
    on: bool,
  },

  AddSecret(NewSecret),
  ReplaceSecret {
    secret: String,
    value: Typed,
  },
  RemoveSecret(String),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NewSecret {
  pub name: String,
  pub value: Typed,
  #[serde(default)]
  pub purpose: String,
  /// `None` for every project.
  #[serde(default)]
  pub project: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NewAccount {
  pub name: String,
  pub agent: AgentKind,
  #[serde(default)]
  pub key: Option<Typed>,
  #[serde(default)]
  pub model: Option<String>,
  #[serde(default)]
  pub effort: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ServerForm {
  /// A new locked value has any name, with the value itself in `typed`, and the runner gives it another. For another
  /// site or another command all of them have to be typed in again.
  pub server: Server,
  #[serde(default)]
  pub typed: BTreeMap<String, Typed>,
}

/// Does not show itself in `{:?}`, so it cannot slip into a log together with the message that carries it.
#[derive(Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Typed(String);

impl Typed {
  pub fn new(value: impl Into<String>) -> Self {
    Self(value.into())
  }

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
    assert_eq!(begins(&settings, app), (Some("a".into()), Mode::Autopilot));
    settings.general.start_with = Some("b".into());
    settings.general.mode = Mode::Read;
    assert_eq!(begins(&settings, app), (Some("b".into()), Mode::Read));
    settings.projects[0].start_with = Some("c".into());
    settings.projects[0].mode = Some(Mode::Autopilot);
    assert_eq!(begins(&settings, app), (Some("c".into()), Mode::Autopilot));
    assert_eq!(begins(&settings, r"E:\code\other"), (Some("b".into()), Mode::Read));

    settings.projects[0].start_with = Some("unknown".into());
    assert_eq!(begins(&settings, app).0, Some("b".into()));
    assert_eq!(begins(&Settings::default(), app), (None, Mode::Autopilot));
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
    let added = Change::AddSecret(NewSecret {
      name: "TOKEN".into(),
      value: Typed::new("made-up-1"),
      purpose: String::new(),
      project: None,
    });
    let replaced = Change::ReplaceSecret {
      secret: "1".into(),
      value: Typed::new("made-up-1"),
    };
    assert!(!format!("{added:?} {replaced:?}").contains("made-up-1"));
  }

  #[test]
  fn secrets_of_a_project_go_before_those_of_the_same_name_for_all() {
    let secret = |id: &str, name: &str, project: Option<&str>| KeptSecret {
      id: id.into(),
      key: String::new(),
      name: name.into(),
      purpose: String::new(),
      project: project.map(Into::into),
      used: None,
    };
    let settings = Settings {
      secrets: vec![
        secret("1", "TOKEN", None),
        secret("2", "OTHER", None),
        secret("3", "TOKEN", Some("app")),
        secret("4", "THIRD", Some("app-2")),
      ],
      ..Settings::default()
    };
    let ids = |project: &str| -> Vec<_> { settings.secrets_of(project).iter().map(|secret| &*secret.id).collect() };
    assert_eq!(ids("app"), ["3", "2"]);
    assert_eq!(ids("app-2"), ["4", "1", "2"]);
    assert_eq!(ids("elsewhere"), ["1", "2"]);

    let settings = Settings {
      secrets: vec![secret("1", "TOKEN", None), secret("2", "token", Some("app"))],
      ..Settings::default()
    };
    let ids: Vec<_> = settings.secrets_of("app").iter().map(|secret| &*secret.id).collect();
    let expected: &[&str] = if cfg!(windows) { &["2"] } else { &["2", "1"] };
    assert_eq!(ids, expected);
  }
}
