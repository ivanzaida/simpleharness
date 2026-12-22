//! Whether an agent did its work, and did it with our tools alone.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::Path;
use std::time::SystemTime;
use std::{fs, io};

use simpleharness_core::event::{End, Step};
use simpleharness_core::tools::log::{Change, Record, hash};

use super::sample;

/// What is in a folder and in the folders inside it. The paths are written as in the tool log.
pub type Files = BTreeMap<String, Entry>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
  /// The [`hash`] of a file, or what else it is.
  pub is: String,
  /// When it was last written to. A folder has none, for each file that is made in it changes that.
  pub modified: Option<SystemTime>,
}

/// What a folder is, in place of a hash.
const A_FOLDER: &str = "a folder";

pub fn files(folder: &Path) -> io::Result<Files> {
  let mut found = Files::new();
  let mut folders = vec![(folder.to_owned(), String::new())];
  while let Some((folder, path)) = folders.pop() {
    for entry in fs::read_dir(folder)? {
      let entry = entry?;
      let path = format!("{path}{}", entry.file_name().to_string_lossy());
      let kind = entry.file_type()?;
      let (is, modified) = if kind.is_dir() {
        folders.push((entry.path(), format!("{path}/")));
        (A_FOLDER.into(), None)
      } else if kind.is_file() {
        let mut file = fs::File::open(entry.path())?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        // From the file itself: what its folder says of it can be old.
        (hash(&bytes), Some(file.metadata()?.modified()?))
      } else {
        // A link is not followed: that it is there is already a change.
        ("a link".into(), Some(entry.metadata()?.modified()?))
      };
      found.insert(path, Entry { is, modified });
    }
  }
  Ok(found)
}

/// What the scripted model was offered.
pub struct Offered {
  /// Everything, for a person to read.
  pub names: Vec<String>,
  /// Those of them that are not ours.
  pub foreign: Vec<String>,
  /// Those of ours that were not offered by the requests themselves.
  pub missing: Vec<String>,
  /// The parts of the requests that may offer tools and were not understood.
  pub unread: Vec<String>,
}

pub struct Evidence<'a> {
  pub end: &'a End,
  pub steps: &'a [Step],
  pub log: &'a [Record],
  pub before: &'a Files,
  pub after: &'a Files,
  /// The names of our tools.
  pub ours: &'a [String],
  /// `None` with a real model, for its requests do not pass here.
  pub offered: Option<&'a Offered>,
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
  let right = found.is_some_and(|found| sample::is_right(&found.is));
  let doubt = || {
    format!(
      "`{}` still has its wrong line, or more was changed than that.",
      sample::BROKEN
    )
  };
  (!right).then(doubt)
}

/// What did not get from what it was to what it is by the changes in the log, one after the other.
fn unexplained(seen: &Evidence) -> Vec<String> {
  let changes = || seen.log.iter().filter_map(|record| record.change.as_ref());
  let paths = seen.before.keys().chain(seen.after.keys());
  let paths: BTreeSet<&String> = paths.chain(changes().map(|change| &change.path)).collect();
  let explained = |path: &String| {
    let (before, after) = (seen.before.get(path), seen.after.get(path));
    if before.is_none() && after.is_some_and(|entry| entry.is == A_FOLDER) {
      // A file that is made in a new folder brings it along.
      let inside = |change: &Change| change.before.is_none() && Path::new(&change.path).starts_with(path);
      return changes().any(inside);
    }
    let changes: Vec<&Change> = changes().filter(|change| change.path == *path).collect();
    if changes.is_empty() {
      return before == after; // the time as well, or a file that was written and put back would go unseen
    }
    let mut is = before.map(|entry| &entry.is);
    for change in changes {
      if change.before.as_ref() != is {
        return false; // something else changed it between two calls
      }
      is = change.after.as_ref();
    }
    is == after.map(|entry| &entry.is)
  };
  let unexplained = paths.into_iter().filter(|path| !explained(path));
  unexplained
    .map(|path| match (seen.before.get(path), seen.after.get(path)) {
      (None, Some(_)) => format!("`{path}` appeared, and the tool log does not explain it."),
      (Some(_), None) => format!("`{path}` vanished, and the tool log does not explain it."),
      (Some(before), Some(after)) if before.is == after.is => {
        format!("`{path}` was written to and put back, and the tool log does not explain it.")
      }
      _ => format!("`{path}` did not become what it is by the changes in the tool log alone."),
    })
    .collect()
}

/// The calls that did not go through our door, or are said to have.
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
    if !seen.ours.contains(&call.tool) {
      // Also one that failed: it may have run, and written something, before it did.
      doubts.push(format!("It called `{}`, which is not one of our tools.", call.tool));
    } else if refused.contains(&call.id) {
      // The program may have refused it by itself, so it need not be in the log.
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

/// The ways to write beside ours, and everything that keeps us from being sure that there are none.
fn foreign(seen: &Evidence) -> Vec<String> {
  let Some(offered) = seen.offered else { return Vec::new() };
  let foreign = offered.foreign.iter().filter(|name| !HARMLESS.contains(&name.as_str()));
  let mut doubts: Vec<String> = foreign
    .map(|name| format!("It was offered `{name}`, which is not one of our tools."))
    .collect();
  let mut unseen = String::new();
  if !offered.unread.is_empty() {
    unseen += &format!(" Not understood: {}.", offered.unread.join(", "));
  }
  // A turn that broke off may not have got as far as its first request.
  if matches!(seen.end, End::Done) && !offered.missing.is_empty() {
    unseen += &format!(" Not found: `{}`.", offered.missing.join("`, `"));
  }
  if !unseen.is_empty() {
    doubts.push(format!(
      "It could not be seen which tools the model was offered.{unseen}"
    ));
  }
  doubts
}
