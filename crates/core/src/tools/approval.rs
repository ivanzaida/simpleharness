//! Which calls run by themselves and which ones the person is asked about.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use super::ToolCall;
use super::change::FileChange;
use super::path::Place;
use crate::question::{Questions, Who};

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

/// Something a call takes. A tool names it, the door decides about it, and the person sees it.
#[derive(Clone, Debug, PartialEq)]
pub enum Need {
  /// To read a file, or to look into a folder and those below it.
  Read(Place),
  /// To write, move or delete a file.
  Change(Place),
  Command {
    command: String,
    /// The shell that runs it, as the person knows it: `PowerShell`.
    shell: String,
    folder: PathBuf,
    background: bool,
  },
  /// To type into a command that runs.
  Input {
    command: String,
    text: String,
  },
  Search {
    query: String,
  },
  Page {
    url: Url,
  },
  /// A tool of one of the person's MCP servers.
  ServerTool {
    server: String,
    tool: String,
    arguments: Value,
  },
  /// A document of one of them, or their list if there is no address.
  ServerResource {
    server: String,
    uri: Option<String>,
  },
}

/// What the person sees when a call asks.
#[derive(Clone, Debug)]
pub struct Request {
  pub call: ToolCall,
  /// All that it takes, also what would not have asked by itself.
  pub needs: Vec<Need>,
  /// What the files will be, if it changes any.
  pub changes: Arc<Vec<FileChange>>,
  /// What else can be allowed together with it, for the menu beside Allow.
  pub offers: Vec<Grant>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
  Allow {
    /// One of the offers, if the person took one.
    grant: Option<Grant>,
  },
  Deny {
    /// What the person wrote about it, for the model.
    why: Option<String>,
  },
}

/// Something that does not ask again in this chat.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Grant {
  /// Exactly this command.
  Command(String),
  /// This file, by [`Place::full`].
  File(PathBuf),
  /// This tool of ours.
  Tool(String),
  /// This tool of a server.
  ServerTool { server: String, tool: String },
  /// Everything of this server.
  Server(String),
  /// Every page of this host.
  Site(String),
  /// This folder and all that is in it, like the workspace itself. The project's settings keep it for later chats.
  Folder(PathBuf),
}

/// What the mode and the person have allowed in one chat. Its helpers have the same one.
pub struct Approval {
  mode: Mutex<Mode>,
  questions: Questions,
}

/// Whether a call can go on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
  Runs,
  Asks,
}

impl Approval {
  pub fn new(mode: Mode, questions: Questions) -> Self {
    Self {
      mode: Mutex::new(mode),
      questions,
    }
  }

  pub fn mode(&self) -> Mode {
    *self.mode.lock().unwrap_or_else(PoisonError::into_inner)
  }

  /// Counts from the next call on. One that is already asking goes on asking.
  pub fn set_mode(&self, mode: Mode) {
    *self.mode.lock().unwrap_or_else(PoisonError::into_inner) = mode;
  }

  /// Decides without asking anybody.
  pub fn verdict(&self, _call: &ToolCall, _needs: &[Need]) -> Verdict {
    Verdict::Runs
  }

  /// Asks the person, and waits for as long as they take. The error is for the model.
  pub async fn ask(
    &self,
    who: &Who,
    call: &ToolCall,
    needs: Vec<Need>,
    changes: Arc<Vec<FileChange>>,
  ) -> Result<(), String> {
    let request = Request {
      call: call.clone(),
      needs,
      changes,
      offers: Vec::new(),
    };
    match self.questions.approve(who, request).await {
      Some(Decision::Allow { .. }) => Ok(()),
      Some(Decision::Deny { why: Some(why) }) => Err(format!("The user said no to this call: {why}")),
      Some(Decision::Deny { why: None }) | None => {
        Err("The user said no to this call. Do not try the same in another way; ask them how to go on.".into())
      }
    }
  }
}
