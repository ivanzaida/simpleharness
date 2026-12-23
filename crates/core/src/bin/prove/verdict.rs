//! Whether everything that happened in a chat was done with our tools alone. What the agents had to do there, each proof
//! judges for itself.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::Path;
use std::time::SystemTime;
use std::{fs, io};

use simpleharness_core::tools::log::{Change, Record, hash};
use simpleharness_link::chat::{Entry as Told, What};
use simpleharness_link::turn::{Ended, HelperNews, Step, ToolAnswer};

/// The tools that every agent is offered, as long as none has to be found first. A helper has them all but `delegate`.
pub const OURS: [&str; 19] = [
  "apply_patch",
  "ask_user",
  "delegate",
  "edit_file",
  "list_files",
  "list_mcp_resources",
  "list_tasks",
  "read_file",
  "read_mcp_resource",
  "run_command",
  "search",
  "send_to_task",
  "skill",
  "stop_task",
  "task_output",
  "update_plan",
  "web_fetch",
  "web_search",
  "write_file",
];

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

/// What a scripted model was offered.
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

/// All that there is to see of a chat, when nobody works in it any more.
pub struct Evidence<'a> {
  /// The whole chat, as the runner told it.
  pub entries: &'a [Told],
  pub log: &'a [Record],
  /// The project before the first agent began, and now.
  pub before: &'a Files,
  pub after: &'a Files,
  /// The names of our tools.
  pub ours: &'a [&'a str],
}

/// What speaks against the chat, whatever its agents had to do. It is proven only if nothing does.
pub fn doubts(seen: &Evidence) -> Vec<String> {
  let mut doubts = unfinished(seen.entries);
  doubts.extend(unexplained(seen));
  doubts.extend(unlogged(seen));
  doubts
}

/// The turns that did not come to their end, those of helpers too.
fn unfinished(entries: &[Told]) -> Vec<String> {
  let (mut open, mut doubts) = (0_u32, Vec::new());
  for entry in entries {
    let (ended, whose) = match &entry.what {
      What::Begun(_) => {
        open += 1;
        continue;
      }
      What::Ended(ended) => {
        open = open.saturating_sub(1);
        (ended, "It")
      }
      What::Helped(helped) => match &helped.what {
        HelperNews::Ended(ended) => (ended, "A helper"),
        _ => continue,
      },
      _ => continue,
    };
    match ended {
      Ended::Done => {}
      Ended::Failed(failure) => doubts.push(failure.sentence.clone()),
      Ended::Stopped => doubts.push(format!("{whose} was stopped.")),
      Ended::Interrupted => doubts.push(format!("{whose} was interrupted, for the runner ended.")),
    }
  }
  if open > 0 {
    doubts.push("The last turn is not over.".into());
  }
  doubts
}

/// What did not get from what it was to what it is by the changes in the log, one after the other.
fn unexplained(seen: &Evidence) -> Vec<String> {
  let changes = || seen.log.iter().flat_map(|record| &record.changes);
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

/// A call of a tool, as the chat has it.
pub struct Called<'a> {
  /// Who called it.
  pub agent: &'a str,
  /// Its number, if it is a helper.
  pub helper: Option<u32>,
  pub tool: &'a str,
  /// The one that was run, which is another one behind `call_tool`.
  pub meant: &'a str,
  id: &'a str,
  /// What it gave, if it is over.
  pub answer: Option<&'a ToolAnswer>,
}

/// Every call in the chat, in its order.
pub fn calls(entries: &[Told]) -> Vec<Called<'_>> {
  let mut calls: Vec<Called> = Vec::new();
  let mut agent = "";
  let mut helpers = BTreeMap::new();
  for entry in entries {
    let (helper, step) = match &entry.what {
      What::Begun(begun) => {
        agent = &begun.agent;
        continue;
      }
      What::Step(step) => (None, step),
      What::Helped(helped) => match &helped.what {
        HelperNews::Begun { by, .. } => {
          helpers.insert(helped.helper, by.agent.as_str());
          continue;
        }
        HelperNews::Step(step) => (Some(helped.helper), step),
        HelperNews::Ended(_) => continue,
      },
      _ => continue,
    };
    match step {
      Step::ToolCall(call) => {
        let behind = (call.tool == "call_tool")
          .then(|| call.arguments["name"].as_str())
          .flatten();
        calls.push(Called {
          agent: helper.map_or(agent, |helper| helpers.get(&helper).copied().unwrap_or_default()),
          helper,
          tool: &call.tool,
          meant: behind.unwrap_or(&call.tool),
          id: &call.id,
          answer: None,
        });
      }
      Step::ToolResult { id, answer } => {
        // The same id can be in an earlier turn.
        let its = calls.iter_mut().rfind(|call| call.helper == helper && call.id == id);
        if let Some(call) = its {
          call.answer = Some(answer);
        }
      }
      Step::Text(_) | Step::Context(_) | Step::Usage(_) | Step::Session(_) | Step::Retry { .. } => {}
    }
  }
  calls
}

/// The calls that did not go through our door, or are said to have.
fn unlogged(seen: &Evidence) -> Vec<String> {
  let over = |failed| -> Vec<&Record> {
    let over = seen.log.iter().filter(|record| !record.begun);
    over.filter(|record| record.failed == failed).collect()
  };
  let (mut logged, mut refused) = (over(false), over(true));
  let mut doubts = Vec::new();
  for call in calls(seen.entries) {
    let agent = call.agent;
    let is_it = |record: &&Record| {
      let whose = (record.agent.as_str(), record.helper_of.is_some());
      whose == (agent, call.helper.is_some()) && record.tool == call.meant
    };
    let failed = call.answer.is_some_and(|answer| answer.failed);
    if !seen.ours.contains(&call.tool) {
      // A name that there is not, given to `call_tool`, looks like a tool of its own in the chat. Our door refused it.
      if let Some(place) = refused.iter().position(is_it).filter(|_| failed) {
        refused.swap_remove(place);
        continue;
      }
      // Also one that failed: it may have run, and written something, before it did.
      doubts.push(format!(
        "{agent} called `{}`, which is not one of our tools.",
        call.tool
      ));
    } else if failed {
      // The program may have refused it by itself, so it need not be in the log.
    } else if let Some(place) = logged.iter().position(is_it) {
      logged.swap_remove(place);
    } else {
      doubts.push(format!("A call of `{}` by {agent} is not in the tool log.", call.meant));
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

/// The ways to write beside ours, and everything that keeps us from being sure that there are none. `agent` is whose model
/// it was, and `done` is false if its turn broke off: it may then not have got as far as its first request.
pub fn foreign(agent: &str, offered: &Offered, done: bool) -> Vec<String> {
  let foreign = offered.foreign.iter().filter(|name| !HARMLESS.contains(&name.as_str()));
  let mut doubts: Vec<String> = foreign
    .map(|name| format!("{agent} was offered `{name}`, which is not one of our tools."))
    .collect();
  let mut unseen = String::new();
  if !offered.unread.is_empty() {
    unseen += &format!(" Not understood: {}.", offered.unread.join(", "));
  }
  if done && !offered.missing.is_empty() {
    unseen += &format!(" Not found: `{}`.", offered.missing.join("`, `"));
  }
  if !unseen.is_empty() {
    doubts.push(format!("It could not be seen which tools {agent} was offered.{unseen}"));
  }
  doubts
}
