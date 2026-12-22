//! The person's own MCP servers.

use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use url::Url;

mod resources;
mod servers;
mod sign_in;

pub use sign_in::{SignIn, SignInError};

/// One server as the person has set it up. It is saved in the settings, and holds no secret itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
  /// As the person calls it, and the only one of this name.
  pub name: String,
  pub on: bool,
  pub place: ServerPlace,
  /// How long a call may take.
  pub timeout: Duration,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerPlace {
  /// Streamable HTTP.
  Web {
    url: Url,
    #[serde(default)]
    headers: Vec<Field>,
    /// For a server that wants a client the person registered themselves.
    #[serde(default)]
    client: Option<Client>,
  },
  /// A program on this computer that speaks over its stdin and stdout.
  Program {
    command: String,
    #[serde(default)]
    arguments: Vec<String>,
    /// Where it starts, the person's own folder if there is none.
    #[serde(default)]
    folder: Option<PathBuf>,
    #[serde(default)]
    environment: Vec<Field>,
  },
}

/// A header or a variable of the environment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Field {
  pub name: String,
  pub value: Value,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Value {
  /// `${NAME}` in it stands for that variable of our own environment.
  Open(String),
  /// The name under which [`Keys`](crate::keys::Keys) has it.
  Locked(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Client {
  pub id: String,
  /// The name under which [`Keys`](crate::keys::Keys) has its secret, if it has one.
  #[serde(default)]
  pub secret: Option<String>,
  #[serde(default)]
  pub scopes: Vec<String>,
}
