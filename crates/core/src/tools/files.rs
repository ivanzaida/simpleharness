//! `read_file` and `edit_file` on one workspace.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use futures_util::future::BoxFuture;
use serde::Deserialize;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::log::{Change, NotDone, Record, ToolLog, hash};
use super::path::{Place, Workspace};
use super::replacement::{Checked, Replacement};
use super::{ToolAnswer, ToolCall, ToolDefinition, Toolbox, edit_file, read_file};

/// A file is held in memory whole, and an edit holds it several times.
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
  /// What it will change, and the new file for it.
  pub edit: Option<(Change, Replacement)>,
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
    let known = state.known.entry(agent.to_owned()).or_default();
    let outcome = self.work_out(call, known);
    state.finish(agent, call, outcome)
  }

  /// Changes nothing. The error is for the model.
  fn work_out(&self, call: &ToolCall, known: &Known) -> Result<Outcome, String> {
    match call.tool.as_str() {
      read_file::NAME => read_file::run(&self.workspace, &call.arguments),
      edit_file::NAME => edit_file::run(&self.workspace, &call.arguments, known),
      other => Err(format!(
        "There is no tool `{other}`. The tools are `{}` and `{}`.",
        read_file::NAME,
        edit_file::NAME
      )),
    }
  }
}

impl State {
  /// Logs the call and, together with that, does what the tool has worked out.
  fn finish(&mut self, agent: &str, call: &ToolCall, outcome: Result<Outcome, String>) -> ToolAnswer {
    // Before the record is written, so that after it only the move can still fail.
    let checked = outcome.and_then(|mut outcome| {
      let edit = outcome.edit.take();
      let edit = edit.map(|(change, new)| new.check().map(|new| (change, new)));
      Ok((outcome, edit.transpose()?))
    });
    let refusal = match checked {
      Ok((Outcome { answer, file, hash, .. }, edit)) => {
        let answer = ToolAnswer::ok(answer);
        let (change, new) = edit.unzip();
        let put = || new.map_or(Ok(()), Checked::put);
        match self.log.append(&Record::new(agent, call, &answer, change), put) {
          Ok(()) => {
            self.known.entry(agent.to_owned()).or_default().insert(file, hash);
            return answer;
          }
          Err(NotDone::Record(error)) => return not_logged(&error),
          Err(NotDone::Act(refusal)) => refusal,
        }
      }
      Err(refusal) => refusal,
    };
    let answer = ToolAnswer::failed(refusal);
    match self.log.append(&Record::new(agent, call, &answer, None), || Ok(())) {
      Err(NotDone::Record(error)) => not_logged(&error),
      _ => answer,
    }
  }
}

fn not_logged(error: &io::Error) -> ToolAnswer {
  ToolAnswer::failed(format!(
    "The tool log cannot be written: {error}. So nothing was done. Tell the user."
  ))
}

/// The error is for the model.
pub fn arguments<'a, A: Deserialize<'a>>(given: &'a Value) -> Result<A, String> {
  // serde would also fill the fields from a list, one after the other.
  if !given.is_object() {
    return Err(
      "The arguments have to be a JSON object with the fields that the tool describes. Either these were something \
       else, or they were not valid JSON. Nothing was done; call the tool again."
        .into(),
    );
  }
  A::deserialize(given).map_err(|error| {
    // A value of the wrong type is in there whole. What is wrong is said before and after it.
    let mut said = error.to_string();
    if said.len() > 300 {
      let (begin, end) = (said.floor_char_boundary(200), said.ceil_char_boundary(said.len() - 60));
      said.replace_range(begin..end, " ... ");
    }
    format!("The arguments are wrong: {said}. Correct them and call the tool again.")
  })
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

#[cfg(test)]
mod tests {
  use serde_json::json;

  use super::*;

  /// What `edit_file` has worked out for a file, with everything that is needed to finish it.
  struct Halfway {
    tools: Shared,
    call: ToolCall,
    outcome: Result<Outcome, String>,
    /// Last, so that the log in it is closed when it is removed.
    folder: tempfile::TempDir,
  }

  impl Halfway {
    /// `src/a.txt` has been read, and in it "one" is about to become "1".
    fn new() -> Self {
      let folder = tempfile::tempdir().unwrap();
      fs::create_dir_all(folder.path().join("app/src")).unwrap();
      fs::write(folder.path().join("app/src/a.txt"), "one").unwrap();
      let log = ToolLog::open(&folder.path().join("log.jsonl")).unwrap();
      let tools = Arc::into_inner(FileTools::new(&folder.path().join("app"), log).unwrap().shared).unwrap();
      let call = |tool: &str, arguments: Value| ToolCall {
        id: "1".into(),
        tool: tool.into(),
        arguments,
      };
      let read = call("read_file", json!({"path": "src/a.txt"}));
      assert!(!tools.call("tester", &read, &CancellationToken::new()).failed);
      let call = call(
        "edit_file",
        json!({"path": "src/a.txt", "old_string": "one", "new_string": "1"}),
      );
      let outcome = tools.work_out(&call, &tools.state.lock().unwrap().known["tester"]);
      assert!(outcome.is_ok());
      Self {
        folder,
        tools,
        call,
        outcome,
      }
    }

    fn app(&self) -> PathBuf {
      self.folder.path().join("app")
    }

    /// Finishes the edit, which has to be refused and to leave nothing in the log but that.
    fn finish_refused(self) -> tempfile::TempDir {
      let mut state = self.tools.state.into_inner().unwrap();
      let answer = state.finish("tester", &self.call, self.outcome);
      assert!(answer.failed);
      assert_eq!(
        answer.text,
        "`src/a.txt` has changed since you read it. Read it again, then edit it."
      );
      let log = fs::read_to_string(self.folder.path().join("log.jsonl")).unwrap();
      let log: Vec<Record> = log.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
      assert_eq!(log.len(), 2);
      assert_eq!(
        (log[1].failed, &log[1].change, &log[1].answer),
        (true, &None, &answer.text)
      );
      self.folder
    }
  }

  #[test]
  fn edit_leaves_a_file_that_was_saved_in_between() {
    let halfway = Halfway::new();
    fs::write(halfway.app().join("src/a.txt"), "one, saved by a person").unwrap();
    let folder = halfway.finish_refused();
    let left = fs::read_to_string(folder.path().join("app/src/a.txt")).unwrap();
    assert_eq!(left, "one, saved by a person");
    assert_eq!(fs::read_dir(folder.path().join("app/src")).unwrap().count(), 1);

    let halfway = Halfway::new();
    fs::remove_file(halfway.app().join("src/a.txt")).unwrap();
    let folder = halfway.finish_refused();
    assert_eq!(fs::read_dir(folder.path().join("app/src")).unwrap().count(), 0);
  }

  #[test]
  fn edit_keeps_others_from_saving_between_the_look_and_the_move() {
    let halfway = Halfway::new();
    let file = halfway.app().join("src/a.txt");
    let (_, new) = halfway.outcome.unwrap().edit.unwrap();
    let checked = new.check().unwrap();
    assert!(fs::write(&file, "one, saved by a person").is_err());
    checked.put().unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "1");
    fs::write(&file, "saved by a person").unwrap();
  }

  #[test]
  fn edit_does_not_follow_a_folder_that_became_a_link_in_between() {
    let halfway = Halfway::new();
    let outside = halfway.folder.path().join("outside");
    fs::rename(halfway.app().join("src"), &outside).unwrap();
    let made = std::process::Command::new("cmd")
      .args(["/c", "mklink", "/J"])
      .args([&halfway.app().join("src"), &outside])
      .output();
    assert!(made.unwrap().status.success());
    let folder = halfway.finish_refused();
    assert_eq!(fs::read_to_string(folder.path().join("outside/a.txt")).unwrap(), "one");
  }
}
