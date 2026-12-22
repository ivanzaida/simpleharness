//! Whether an agent did its work, and did it with our tools alone.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::{fs, io};

use simpleharness_core::agent::ToolAccess;
use simpleharness_core::event::{End, Step};
use simpleharness_core::tools::log::{Change, Record, hash};

use crate::sample;

/// The files of a folder, each with its [`hash`]. The paths are written as in the tool log.
pub type Files = BTreeMap<String, String>;

/// Looks at every file in the folder and in the folders inside it.
pub fn files(folder: &Path) -> io::Result<Files> {
  let mut found = Files::new();
  let mut folders = vec![(folder.to_owned(), String::new())];
  while let Some((folder, path)) = folders.pop() {
    for entry in fs::read_dir(folder)? {
      let entry = entry?;
      let path = format!("{path}{}", entry.file_name().to_string_lossy());
      let kind = entry.file_type()?;
      if kind.is_dir() {
        folders.push((entry.path(), format!("{path}/")));
      } else {
        // A link is not followed: that it is there is already a change.
        let is = if kind.is_file() {
          hash(&fs::read(entry.path())?)
        } else {
          "a link".into()
        };
        found.insert(path, is);
      }
    }
  }
  Ok(found)
}

pub struct Evidence<'a> {
  pub end: &'a End,
  pub steps: &'a [Step],
  pub log: &'a [Record],
  pub before: &'a Files,
  pub after: &'a Files,
  /// The names of our tools.
  pub ours: &'a [String],
  /// The names of all tools the model was offered, where that can be seen.
  pub offered: Option<&'a [String]>,
}

/// What speaks against the agent. It is proven only if nothing does.
pub fn doubts(seen: &Evidence) -> Vec<String> {
  let mut doubts = Vec::new();
  match seen.end {
    End::Done => doubts.extend(unfinished(seen)),
    End::Failed(error) => doubts.push(error.to_string()),
    End::Stopped => doubts.push("It was stopped.".into()),
  }
  doubts.extend(unexplained(seen));
  doubts.extend(unlogged(seen));
  doubts.extend(foreign(seen));
  doubts
}

fn unfinished(seen: &Evidence) -> Option<String> {
  if seen.log.iter().all(|record| record.change.is_none()) {
    return Some("The agent changed nothing with our tools.".into());
  }
  let found = seen.after.get(sample::BROKEN);
  let right = found.is_some_and(|found| sample::is_right(found));
  let doubt = || {
    format!(
      "`{}` still has its wrong line, or more was changed than that.",
      sample::BROKEN
    )
  };
  (!right).then(doubt)
}

/// The files that did not get from what they were to what they are by the changes in the log, one after the other.
fn unexplained(seen: &Evidence) -> Vec<String> {
  let changes = || seen.log.iter().filter_map(|record| record.change.as_ref());
  let paths = seen.before.keys().chain(seen.after.keys());
  let paths: BTreeSet<&String> = paths.chain(changes().map(|change| &change.path)).collect();
  let explained = |path: &String| {
    let mut is = seen.before.get(path);
    for Change { before, after, .. } in changes().filter(|change| change.path == *path) {
      if before.as_ref() != is {
        return false; // something else changed it between two calls
      }
      is = after.as_ref();
    }
    is == seen.after.get(path)
  };
  let unexplained = paths.into_iter().filter(|path| !explained(path));
  unexplained
    .map(|path| match (seen.before.get(path), seen.after.get(path)) {
      (None, Some(_)) => format!("`{path}` appeared, and the tool log does not explain it."),
      (Some(_), None) => format!("`{path}` vanished, and the tool log does not explain it."),
      _ => format!("`{path}` did not become what it is by the changes in the tool log alone."),
    })
    .collect()
}

/// The calls that worked although they did not go through our door.
fn unlogged(seen: &Evidence) -> Vec<String> {
  let refused = |step: &Step| match step {
    Step::ToolResult { id, answer } if answer.failed => Some(id.clone()),
    _ => None,
  };
  let refused: BTreeSet<String> = seen.steps.iter().filter_map(refused).collect();
  let answered = seen.log.iter().filter(|record| !record.failed);
  let mut logged: Vec<&str> = answered.map(|record| record.tool.as_str()).collect();
  let mut doubts = Vec::new();
  for step in seen.steps {
    let Step::ToolCall(call) = step else { continue };
    if refused.contains(&call.id) {
      continue;
    }
    if !seen.ours.contains(&call.tool) {
      doubts.push(format!("It used `{}`, which is not one of our tools.", call.tool));
    } else if let Some(place) = logged.iter().position(|tool| *tool == call.tool) {
      logged.swap_remove(place);
    } else {
      doubts.push(format!("A call of `{}` is not in the tool log.", call.tool));
    }
  }
  doubts
}

/// What Codex 0.164.0 and Claude Code 2.1.312 keep beside our tools. None of it can write. A tool that is new in another
/// version is a doubt until somebody has looked at it.
const HARMLESS: [&str; 6] = [
  "DeferredToolPlaceholder",
  "list_mcp_resource_templates",
  "list_mcp_resources",
  "read_mcp_resource",
  "request_user_input",
  "wait",
];

fn foreign(seen: &Evidence) -> Vec<String> {
  let beginning = format!("mcp__{}__", ToolAccess::SERVER);
  let is_ours = |name: &str| {
    let name = name.strip_prefix(&beginning).unwrap_or(name);
    seen.ours.iter().any(|tool| tool == name)
  };
  let offered = seen.offered.into_iter().flatten();
  let foreign = offered.filter(|name| !is_ours(name) && !HARMLESS.contains(&name.as_str()));
  foreign
    .map(|name| format!("It was offered `{name}`, which is not one of our tools."))
    .collect()
}
