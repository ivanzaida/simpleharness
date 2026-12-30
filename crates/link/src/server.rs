mod covered;
mod locked;

use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::told::Told;

pub use covered::{is_shell, may_be_secret, names_a_secret};
pub use locked::{exchange_marks, has_mark, mark};

/// What the person has switched for one chat. A server that is not in it is as the settings have it.
pub type Switches = BTreeMap<String, bool>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
  pub name: String,
  pub on: bool,
  pub place: ServerPlace,
  pub timeout: Duration,
}

impl Server {
  pub const TIMEOUTS: RangeInclusive<Duration> = Duration::from_secs(1)..=Duration::from_hours(24);

  pub fn is_on_in(&self, switches: &Switches) -> bool {
    switches.get(&self.name).copied().unwrap_or(self.on)
  }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerPlace {
  /// Its address, like the arguments of a program, can hold a [`mark`] in the place of a locked value.
  Web {
    url: Url,
    #[serde(default)]
    headers: Vec<Field>,
    #[serde(default)]
    client: Option<Client>,
  },
  Program {
    command: String,
    #[serde(default)]
    arguments: Vec<String>,
    /// Without one it is the person's own folder.
    #[serde(default)]
    folder: Option<String>,
    #[serde(default)]
    environment: Vec<Field>,
  },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Field {
  pub name: String,
  pub value: Value,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Value {
  /// `${NAME}` in it stands for that variable of the runner's environment.
  Open(String),
  /// Not the value, but the name under which the runner's store of keys has it.
  Locked(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Client {
  pub id: String,
  /// Here too only the name in the store of keys.
  #[serde(default)]
  pub secret: Option<String>,
  #[serde(default)]
  pub scopes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerStatus {
  pub name: String,
  pub state: ServerState,
  #[serde(default)]
  pub signed_in: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerState {
  Off,
  Connecting,
  Ready {
    tools: Vec<ServerTool>,
    left_out: Vec<Told>,
  },
  NeedsSignIn,
  Failed {
    why: Told,
    output: String,
    /// It will be connected again by itself. Otherwise it waits for the person.
    again: bool,
  },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerTool {
  pub name: String,
  /// On one line, and only the beginning of a long one.
  pub description: String,
}
