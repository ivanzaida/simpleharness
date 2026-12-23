//! The person's own MCP servers, as they set them up.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use url::Url;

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
    folder: Option<String>,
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
  /// `${NAME}` in it stands for that variable of the runner's environment.
  Open(String),
  /// The name under which the runner's store of keys has it.
  Locked(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Client {
  pub id: String,
  /// The name under which the runner's store of keys has its secret, if it has one.
  #[serde(default)]
  pub secret: Option<String>,
  #[serde(default)]
  pub scopes: Vec<String>,
}

/// How one server is doing, for the window.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerStatus {
  /// The [`Server::name`].
  pub name: String,
  pub state: ServerState,
  /// The runner has a sign-in of the person for it, which [`Ask::SignOutOfServer`](crate::messages::Ask::SignOutOfServer)
  /// takes away.
  #[serde(default)]
  pub signed_in: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerState {
  /// Switched off by the person.
  Off,
  Connecting,
  Ready {
    tools: Vec<ServerTool>,
    /// In whole sentences: how many tools are missing here and why.
    left_out: Option<String>,
  },
  /// The person has to sign in, in their browser.
  NeedsSignIn,
  Failed {
    /// In whole sentences.
    why: String,
    /// The end of what the program has written about it, empty for a server on the web.
    output: String,
    /// It will be connected again by itself. Otherwise it waits for the person.
    again: bool,
  },
}

/// A tool as the server calls and describes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerTool {
  pub name: String,
  /// On one line, and only the beginning of a long one.
  pub description: String,
}
