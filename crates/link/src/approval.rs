//! What the person is asked before a call runs, as they see it.
//!
//! The runner has [written out](crate::visible::written_out) what hides in the texts of an [`Approval`], so whoever shows
//! one need not think of it. Only the texts of files are as they are, and a [`FileChange`] that belongs to no approval has
//! its path as it is, too.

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
///
/// It is saved with the chat, so a field that comes later has a default.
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
    /// Why it asks, or why it can only be allowed by itself, although it is inside. The person reads it beside the path.
    #[serde(default)]
    special: Option<Special>,
  },
  Change {
    path: String,
    outside: bool,
    #[serde(default)]
    special: Option<Special>,
  },
  /// Whoever does not show all of the command has to say how much more there is: what matters can stand at its end, behind
  /// a hundred lines or a thousand spaces.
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

/// What makes a file different from the others in the workspace.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Special {
  /// Its name says that it is likely to hold keys.
  Keys,
  /// Other programs run what is in it, or obey it, without asking anybody: git the files in `.git/hooks`, npm its
  /// `.npmrc`. This is the name in its path that says so.
  Runs(String),
  /// It is in this folder, which git takes for a repository or can take for one after the change. Or the folder only holds
  /// the parts of one that is somewhere else, and need not look like a repository. In both git runs what the `config` in there
  /// names, and the hooks.
  Repository(String),
}

/// One file before and after. `None` where there is none. If the two are too large together, both are left out.
///
/// Both texts are as they are in the file, with whatever hides in them: elsewhere they are compared with the file. Whoever
/// shows them has to put them through [`written_out`](crate::visible::written_out) first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileChange {
  /// In an [`Approval`] it is written out. In the answer to [`Ask::FileChange`](crate::messages::Ask::FileChange) it is as
  /// on the disk, like [`Edited::path`](crate::changes::Edited::path), and has to go through
  /// [`written_out`](crate::visible::written_out) before it is shown. That does no harm to one that was written out already.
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
  /// One of our own, for the files inside the workspace that have nothing [`Special`].
  Tool(String),
  ServerTool {
    server: String,
    tool: String,
  },
  /// Everything of this server, as long as it is set up as it is now.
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
