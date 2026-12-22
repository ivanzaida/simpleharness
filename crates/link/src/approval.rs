//! What the person is asked before a call runs, as they see it.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use crate::turn::ToolCall;

/// How much an agent may do in a chat without asking.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
  /// Read in the workspace.
  Read,
  /// Read and write in the workspace.
  #[default]
  Write,
  /// Everything. Nothing asks.
  Autopilot,
}

/// May this call run?
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Approval {
  /// Its arguments are `null` if they are too large to be shown. What of them matters is in the needs and the changes, and
  /// those say what is left out.
  pub call: ToolCall,
  /// All that it takes, also what would not have asked by itself.
  pub needs: Vec<Need>,
  /// What the files will be, if it changes any.
  pub changes: Vec<FileChange>,
  /// What else can be allowed together with it, for the menu beside Allow.
  pub offers: Vec<Offer>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Need {
  Read {
    path: String,
    /// Neither in the project nor in a trusted folder.
    outside: bool,
  },
  Change {
    path: String,
    outside: bool,
  },
  Command {
    command: String,
    shell: String,
    folder: String,
    background: bool,
  },
  /// To type into a command that runs.
  Input {
    command: String,
    text: Part<String>,
    /// Whether its input is closed after the text. A program that reads to the end, such as `sort`, begins only then.
    close: bool,
  },
  Search {
    query: String,
  },
  Page {
    url: Url,
  },
  ServerTool {
    server: String,
    tool: String,
    arguments: Part<Value>,
  },
  ServerResource {
    server: String,
    uri: Option<String>,
  },
}

/// One file before and after. `None` where there is none. If the two are too large together, both are left out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileChange {
  pub path: String,
  pub before: Option<Part<String>>,
  pub after: Option<Part<String>>,
}

/// All of something, or only how large it is if that is too much to be shown. The person has to be told then that they do
/// not see it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part<T> {
  Whole(T),
  LeftOut { bytes: u64 },
}

/// Something that would not ask again in this chat. Each is enough for the whole call, except the folder: that only
/// becomes a part of the workspace.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Offer {
  /// Exactly this one, in the same folder and shell.
  Command(String),
  /// To read this file, or also to change it if the call would do that.
  File(String),
  /// One of our own, for files inside the workspace that are not in a `.git`.
  Tool(String),
  ServerTool {
    server: String,
    tool: String,
  },
  Server(String),
  /// The host, with its port unless that is the usual one of `https`.
  Site(String),
  /// Everything in it, like the project itself. The project's settings keep it for later chats.
  Folder(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
  Allow {
    /// The place of the offer the person took, in [`Approval::offers`]. Only what was offered can be allowed.
    offer: Option<usize>,
  },
  Deny {
    /// What the person wrote about it, for the model.
    why: Option<String>,
  },
}
