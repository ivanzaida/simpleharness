use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use crate::chat::ChatId;
use crate::later::Times;
use crate::turn::ToolCall;
use crate::worktree::Look;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
  Read,
  #[default]
  Write,
  Autopilot,
}

/// The runner has put its texts through [`written_out`](crate::visible::written_out), but not those of the files. A path in it
/// comes from [`name_written_out`](crate::visible::name_written_out).
/// It is saved with the chat, so a field that comes later needs a default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Approval {
  /// Its arguments are `null` if they are too large to be shown.
  pub call: ToolCall,
  pub needs: Vec<Need>,
  pub changes: Vec<FileChange>,
  pub offers: Vec<Offer>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Need {
  Read {
    path: String,
    outside: bool,
    #[serde(default)]
    special: Option<Special>,
  },
  Change {
    path: String,
    outside: bool,
    #[serde(default)]
    special: Option<Special>,
  },
  /// Whoever cuts the command has to say how much is missing: what matters can stand at its end.
  Command {
    command: String,
    /// Empty if a program is started without one, as a command in JavaScript does it.
    shell: String,
    folder: String,
    /// The one in which whoever asks works, which for a helper can be a worktree of its own.
    #[serde(default)]
    is_own_folder: bool,
    background: bool,
    /// By their names. They are asked about in every mode.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    secrets: Vec<String>,
  },
  Input {
    command: String,
    text: Part<String>,
    close: bool,
  },
  /// In the terminal of the chat.
  Terminal {
    typed: Part<Vec<Typed>>,
  },
  Search {
    query: String,
    #[serde(default)]
    with: Option<String>,
  },
  Page {
    url: Url,
  },
  Open {
    url: Url,
    script: Part<String>,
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
  Later {
    message: String,
    times: Times,
  },
  Message {
    to: ChatId,
    title: String,
    text: String,
    /// The mode of that chat. It is there only if that one may do more, and then each message is asked about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    may_do_more: Option<Mode>,
  },
  /// A program of the person's computer. There is no offer beside it: a yes holds for the rest of the chat.
  App {
    /// What it calls itself.
    name: String,
    /// `None` if it is not signed.
    maker: Option<String>,
    /// Its file, or the ID of one from a package.
    file: String,
    far_reaching: Option<FarReaching>,
    script: Part<String>,
  },
  /// In every program that is allowed in the chat. A yes holds as that to an app does.
  MouseAndKeyboard {
    script: Part<String>,
  },
  /// It is asked about in every mode, and only if something would be lost. The names in it are as on the disk, as in every [`Look`].
  DeleteWorktree(Box<Look>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FarReaching {
  Browser,
  Editor,
  Explorer,
  /// Of Windows.
  Settings,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Special {
  Keys,
  /// Other programs run or obey it. The text is only the name in its path that says so, such as `.npmrc`.
  Runs(String),
  /// The folder need not look like a repository: git runs the hooks in it and what its `config` names all the same.
  Repository(String),
}

/// The texts are as in the file: put them through [`written_out`](crate::visible::written_out) before they are shown.
/// If the two are too large together, both are left out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileChange {
  /// Written out in an [`Approval`], but not in the answer to [`Ask::FileChange`](crate::messages::Ask::FileChange).
  pub path: String,
  pub before: Option<Part<String>>,
  pub after: Option<Part<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Typed {
  Text(String),
  /// By its name, such as `Enter` or `Ctrl+C`. So a text that says the same is told from it.
  Key(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part<T> {
  Whole(T),
  LeftOut { bytes: u64 },
}

/// Each is enough for the whole call, except a folder, that only becomes a part of the workspace, and secrets, which are only for
/// their commands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Offer {
  /// Only in the same folder and shell.
  Command(String),
  /// To read it, and to change it only if the call would do that.
  File(String),
  /// Not for a file outside the workspace, or one with a [`Special`].
  Tool(String),
  ServerTool {
    server: String,
    tool: String,
  },
  /// Only as long as it is set up as it is now.
  Server(String),
  Site(String),
  /// Unlike the others, this is kept for later chats.
  Folder(String),
  /// Those of the question alone, for every command in this chat that names them. The command itself asks as before.
  Secrets(Vec<String>),
  WithItsAnswer,
  AllBetween,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
  Allow {
    /// Its place in [`Approval::offers`], counted from 0.
    offer: Option<usize>,
  },
  Deny {
    why: Option<String>,
  },
}
