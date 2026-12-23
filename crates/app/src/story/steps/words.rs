use std::iter::once;

use serde_json::Value;
use simpleharness_link::changes::How;
use simpleharness_link::visible::written_out;
use simpleharness_ui::words::{count, short_path, split_path};

use crate::place::Pane;
use crate::story::Word;
use crate::story::steps::Call;

#[derive(Clone, Copy)]
pub struct Verb {
  pub wants: &'static str,
  pub does: &'static str,
  pub did: &'static str,
}

const fn verb(wants: &'static str, does: &'static str, did: &'static str) -> Verb {
  Verb { wants, does, did }
}

const READ: Verb = verb("Read", "Reading", "Read");
const LIST: Verb = verb("List", "Listing", "Listed");
const SEARCH: Verb = verb("Search", "Searching", "Searched");
const WRITE: Verb = verb("Write", "Writing", "Wrote");
const EDIT: Verb = verb("Edit", "Editing", "Edited");
const DELETE: Verb = verb("Delete", "Deleting", "Deleted");
const RUN: Verb = verb("Run", "Running", "Ran");
const START: Verb = verb("Start", "Starting", "Started");
const STOP: Verb = verb("Stop", "Stopping", "Stopped");
const SEND: Verb = verb("Send", "Sending", "Sent");
const CLOSE: Verb = verb("Close", "Closing", "Closed");
const ASK: Verb = verb("Ask", "Asking", "Asked");
const UPDATE: Verb = verb("Update", "Updating", "Updated");
const DELEGATE: Verb = verb("Delegate", "Delegating", "Delegated");
const USE: Verb = verb("Use", "Using", "Used");

pub fn text<'a>(arguments: &'a Value, name: &str) -> Option<&'a str> {
  let text = arguments.get(name)?.as_str()?;
  (!text.trim().is_empty()).then_some(text)
}

pub fn one_line(text: &str) -> String {
  let lines = text.split(['\n', '\r', '\t']).map(|line| line.trim_matches(' '));
  let lines: Vec<&str> = lines.filter(|line| !line.is_empty()).collect();
  written_out(&lines.join(" ")).into_owned()
}

fn plain(text: impl Into<String>) -> Word {
  Word::Plain(text.into())
}

fn code(text: &str) -> Word {
  Word::Code(one_line(text))
}

fn name(path: &str) -> String {
  one_line(split_path(path).0)
}

/// Files are links only once they can be looked at.
pub fn words(call: &Call, is_done: bool) -> (Verb, Vec<Word>) {
  let given = |name: &str| text(&call.arguments, name);
  let task = || match (&call.aims, call.arguments.get("task")) {
    (Some(command), _) => code(command),
    (None, Some(Value::Number(task))) => plain(format!("task {task}")),
    (None, _) => plain("a task"),
  };
  match &*call.tool {
    "read_file" => (READ, vec![file(given("path"), is_done)]),
    "list_files" => {
      let folder = folder(call);
      let words = match (given("pattern"), folder) {
        (Some(pattern), folder) => once(code(pattern)).chain(folder.map(inside)).collect(),
        (None, Some(folder)) => vec![plain(folder)],
        (None, None) => vec![plain("the files")],
      };
      (LIST, words)
    }
    "search" => {
      let pattern = given("pattern").map_or_else(|| plain("something"), code);
      let words = [plain("for"), pattern].into_iter();
      (SEARCH, words.chain(folder(call).map(inside)).collect())
    }
    "write_file" => (
      WRITE,
      vec![plain(given("path").map_or_else(|| "a file".to_owned(), name))],
    ),
    "edit_file" | "apply_patch" => edited(call),
    "run_command" => {
      let verb = if call.starts() { START } else { RUN };
      (verb, vec![given("command").map_or_else(|| plain("a command"), code)])
    }
    "task_output" => (READ, vec![plain("the output of"), task()]),
    "list_tasks" => (LIST, vec![plain("the tasks")]),
    "stop_task" => (STOP, vec![task()]),
    "send_to_task" => match given("text") {
      Some(text) => (SEND, vec![code(text), plain("to"), task()]),
      None if call.arguments.get("close_input") == Some(&Value::Bool(true)) => {
        (CLOSE, vec![plain("the input of"), task()])
      }
      None => (SEND, vec![plain("Enter to"), task()]),
    },
    "ask_user" => {
      let given = call.arguments.get("questions").and_then(Value::as_array);
      let many = call.asking.as_ref().map(|asking| asking.many());
      let many = many.or(given.map(Vec::len)).filter(|many| *many > 0);
      let questions = many.map_or_else(|| "a question".to_owned(), |many| count(many, "question", "questions"));
      (ASK, vec![plain(questions)])
    }
    "update_plan" => (UPDATE, vec![plain("the plan")]),
    "skill" => {
      let skill = given("skill").map(code);
      (READ, once(plain("the skill")).chain(skill).collect())
    }
    "delegate" => (DELEGATE, vec![plain(handed(call))]),
    "find_tools" => (
      SEARCH,
      once(plain("the tools for")).chain(given("query").map(code)).collect(),
    ),
    "web_search" => (
      SEARCH,
      once(plain("the web for")).chain(given("query").map(code)).collect(),
    ),
    "web_fetch" => (READ, vec![given("url").map_or_else(|| plain("a page"), code)]),
    "list_mcp_resources" => {
      let servers = given("server").map_or_else(|| "all servers".to_owned(), one_line);
      (LIST, vec![plain(format!("the resources of {servers}"))])
    }
    "read_mcp_resource" => {
      let resource = given("uri").map_or_else(|| plain("a resource"), code);
      let server = given("server").map(|server| plain(format!("from {}", one_line(server))));
      (READ, once(resource).chain(server).collect())
    }
    "call_tool" => (USE, vec![used(call, given("name").unwrap_or("call_tool"))]),
    tool => (USE, vec![used(call, tool)]),
  }
}

fn used(call: &Call, tool: &str) -> Word {
  if let Some((server, tool)) = &call.permit.server_tool {
    return code(&format!("{server} {tool}"));
  }
  match tool.split_once("__") {
    Some((server, tool)) if !server.is_empty() && !tool.is_empty() => code(&format!("{server} {tool}")),
    _ => code(tool),
  }
}

fn folder(call: &Call) -> Option<String> {
  let path = text(&call.arguments, "path").filter(|path| !matches!(*path, "." | "./" | ".\\"));
  path.map(|path| short_path(&one_line(path), 60))
}

fn inside(folder: String) -> Word {
  plain(format!("in {folder}"))
}

fn file(path: Option<&str>, is_link: bool) -> Word {
  match path {
    Some(path) if is_link => Word::Link {
      name: name(path),
      opens: Pane::File { path: path.to_owned() },
    },
    Some(path) => plain(name(path)),
    None => plain("a file"),
  }
}

fn handed(call: &Call) -> String {
  let given = |name: &str| text(&call.arguments, name).map(one_line);
  let (work, agent) = match &call.handed {
    Some(handed) => (Some(handed.name.clone()), Some(handed.agent.clone())),
    None => (given("name"), given("agent")),
  };
  let work = work.unwrap_or_else(|| "a task".to_owned());
  match agent {
    Some(agent) => format!("{work} to {agent}"),
    None => format!("{work} to a helper"),
  }
}

fn edited(call: &Call) -> (Verb, Vec<Word>) {
  let (deletes, words) = match &*call.changes {
    [] => {
      let files = wanted(call);
      let words = match &*files {
        [] => plain("a file"),
        [(path, _)] => plain(name(path)),
        files => plain(count(files.len(), "file", "files")),
      };
      (!files.is_empty() && files.iter().all(|(_, deletes)| *deletes), words)
    }
    [file] => {
      let link = Word::Link {
        name: name(&file.path),
        opens: Pane::Changes {
          file: Some(file.path.clone()),
        },
      };
      (file.how == How::Deleted, link)
    }
    files => {
      let words = plain(count(files.len(), "file", "files"));
      (files.iter().all(|file| file.how == How::Deleted), words)
    }
  };
  (if deletes { DELETE } else { EDIT }, vec![words])
}

fn wanted(call: &Call) -> Vec<(&str, bool)> {
  let Some(patch) = text(&call.arguments, "patch") else {
    return text(&call.arguments, "path")
      .map(|path| (path, false))
      .into_iter()
      .collect();
  };
  let mut files: Vec<(&str, bool)> = Vec::new();
  for line in patch.lines() {
    let named = |begin: &str| line.strip_prefix(begin).map(str::trim);
    let deleted = named("*** Delete File: ").map(|path| (path, true));
    let changed = named("*** Update File: ").or_else(|| named("*** Add File: "));
    let file = deleted.or(changed.map(|path| (path, false)));
    files.extend(file.filter(|(path, _)| files.iter().all(|(other, _)| other != path)));
  }
  files
}
