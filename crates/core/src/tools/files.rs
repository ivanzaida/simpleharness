//! `read_file` and `edit_file` on one workspace.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use futures_util::future::BoxFuture;
use serde::Deserialize;
use serde_json::Value;
use tempfile::TempPath;
use tokio_util::sync::CancellationToken;

use super::log::{Change, NotDone, Record, ToolLog, hash};
use super::path::{Place, Workspace};
use super::{ToolAnswer, ToolCall, ToolDefinition, Toolbox, edit_file, read_file};

/// A file is held in memory whole, and an edit holds it three times.
pub const LARGEST_FILE: u64 = 128 * 1024 * 1024;

pub struct FileTools {
  shared: Arc<Shared>,
}

struct Shared {
  workspace: Workspace,
  /// Held for a whole call. So the calls happen one after the other, and the log tells them in that order.
  state: Mutex<State>,
}

struct State {
  log: ToolLog,
  /// For each agent, the files it knows and their hash at that time.
  known: HashMap<String, Known>,
}

/// By the full path of [`Place`].
pub type Known = HashMap<PathBuf, String>;

/// What a tool has worked out. Up to here it has changed nothing.
pub struct Outcome {
  pub answer: String,
  /// The file it was about, and the hash of what the agent now knows of it.
  pub file: PathBuf,
  pub hash: String,
  /// What it will change, and the new file, ready to take the place of the old one.
  pub edit: Option<(Change, TempPath)>,
}

impl FileTools {
  pub fn new(workspace: &Path, log: ToolLog) -> io::Result<Self> {
    let shared = Shared {
      workspace: Workspace::open(workspace)?,
      state: Mutex::new(State {
        log,
        known: HashMap::new(),
      }),
    };
    Ok(Self {
      shared: Arc::new(shared),
    })
  }
}

impl Toolbox for FileTools {
  fn definitions(&self) -> Vec<ToolDefinition> {
    vec![read_file::definition(), edit_file::definition()]
  }

  fn call<'a>(&'a self, agent: &'a str, call: ToolCall) -> BoxFuture<'a, ToolAnswer> {
    Box::pin(async move {
      let given_up = CancellationToken::new();
      let _guard = given_up.clone().drop_guard();
      let (shared, agent) = (self.shared.clone(), agent.to_owned());
      // Work with files blocks. Here it also goes on to its end when this future is dropped, so that a change and its
      // record stay together.
      let work = tokio::task::spawn_blocking(move || shared.call(&agent, &call, &given_up));
      work.await.unwrap_or_else(|error| {
        tracing::error!(%error, "a file tool broke");
        ToolAnswer::failed("The tool broke because of a fault in simpleharness. Tell the user.")
      })
    })
  }
}

impl Shared {
  /// The one function every call passes: it checks, runs and logs.
  fn call(&self, agent: &str, call: &ToolCall, given_up: &CancellationToken) -> ToolAnswer {
    let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
    // After a stop, nothing that was still waiting begins.
    if given_up.is_cancelled() {
      return ToolAnswer::failed("The call was given up.");
    }
    let State { log, known } = &mut *state;
    let known = known.entry(agent.to_owned()).or_default();

    let outcome = match call.tool.as_str() {
      read_file::NAME => read_file::run(&self.workspace, &call.arguments),
      edit_file::NAME => edit_file::run(&self.workspace, &call.arguments, known),
      other => Err(format!(
        "There is no tool `{other}`. The tools are `{}` and `{}`.",
        read_file::NAME,
        edit_file::NAME
      )),
    };
    let refusal = match outcome {
      Ok(Outcome {
        answer,
        file,
        hash,
        edit,
      }) => {
        let answer = ToolAnswer::ok(answer);
        let (change, new) = edit.unzip();
        // `rename` also replaces a file that somebody is reading. `TempPath::persist` does not.
        let replace = || new.map_or(Ok(()), |new| fs::rename(new, &file));
        match log.append(&Record::new(agent, call, &answer, change), replace) {
          Ok(()) => {
            known.insert(file, hash);
            return answer;
          }
          Err(NotDone::Record(error)) => return not_logged(&error),
          Err(NotDone::Act(error)) => format!(
            "The file could not be replaced: {error}. Nothing was changed. Another program may have it open; try again."
          ),
        }
      }
      Err(refusal) => refusal,
    };
    let answer = ToolAnswer::failed(refusal);
    match log.append(&Record::new(agent, call, &answer, None), || Ok(())) {
      Ok(()) => answer,
      Err(NotDone::Record(error) | NotDone::Act(error)) => not_logged(&error),
    }
  }
}

fn not_logged(error: &io::Error) -> ToolAnswer {
  ToolAnswer::failed(format!(
    "The tool log cannot be written: {error}. So nothing was done. Tell the user."
  ))
}

pub fn arguments<'a, A: Deserialize<'a>>(given: &'a Value) -> Result<A, String> {
  A::deserialize(given).map_err(|error| format!("The arguments are wrong: {error}. Correct them and call it again."))
}

/// A whole text file.
pub struct Text {
  /// With its byte order mark, if it has one.
  pub whole: String,
  pub hash: String,
}

pub const BYTE_ORDER_MARK: char = '\u{feff}';

impl Text {
  /// The error is for the model.
  pub fn open(place: &Place) -> Result<Self, String> {
    let shown = &place.shown;
    let unreadable = |error: io::Error| match error.kind() {
      io::ErrorKind::NotFound => format!("There is no file `{shown}`. Check the path; it begins at the workspace."),
      _ => format!("`{shown}` cannot be read: {error}."),
    };
    let found = fs::metadata(&place.full).map_err(unreadable)?;
    if found.is_dir() {
      return Err(format!("`{shown}` is a folder. Give the path of a file in it."));
    }
    if found.len() > LARGEST_FILE {
      return Err(format!(
        "`{shown}` has {} MB, and the file tools stop at {} MB. Ask the user for the part you need.",
        found.len() >> 20,
        LARGEST_FILE >> 20
      ));
    }
    let bytes = fs::read(&place.full).map_err(unreadable)?;
    let hash = hash(&bytes);
    match String::from_utf8(bytes) {
      Ok(whole) if !whole.contains('\0') => Ok(Self { whole, hash }),
      _ => Err(format!(
        "`{shown}` is a binary file, or text in another encoding than UTF-8. The file tools cannot show or change it. \
         Work without it, or ask the user about its contents."
      )),
    }
  }

  /// Without the byte order mark.
  pub fn body(&self) -> &str {
    self.whole.strip_prefix(BYTE_ORDER_MARK).unwrap_or(&self.whole)
  }
}
