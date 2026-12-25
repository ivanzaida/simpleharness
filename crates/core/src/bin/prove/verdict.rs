use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::Path;
use std::time::SystemTime;
use std::{fs, io};

use simpleharness_core::tools::log::{Change, Record, hash};
use simpleharness_link::chat::{Entry as Told, What};
use simpleharness_link::turn::{Ended, HelperNews, Step, ToolAnswer};

pub const OURS: [&str; 21] = [
  "apply_patch",
  "ask_user",
  "browser",
  "delegate",
  "edit_file",
  "list_files",
  "list_mcp_resources",
  "list_tasks",
  "present_plan",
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

pub type Files = BTreeMap<String, Entry>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
  pub is: String,
  /// A folder has none, for each file that is made in it changes that.
  pub modified: Option<SystemTime>,
}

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
        ("a link".into(), Some(entry.metadata()?.modified()?))
      };
      found.insert(path, Entry { is, modified });
    }
  }
  Ok(found)
}

pub struct Offered {
  pub names: Vec<String>,
  pub foreign: Vec<String>,
  pub missing: Vec<String>,
  pub unread: Vec<String>,
}

pub struct Evidence<'a> {
  pub entries: &'a [Told],
  pub log: &'a [Record],
  pub before: &'a Files,
  pub after: &'a Files,
  pub ours: &'a [&'a str],
}

pub fn doubts(seen: &Evidence) -> Vec<String> {
  let mut doubts = unfinished(seen.entries);
  doubts.extend(unexplained(seen));
  doubts.extend(unlogged(seen));
  doubts
}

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
      Ended::Failed(failure) => doubts.push(failure.told.sentence.clone()),
      Ended::Stopped => doubts.push(format!("{whose} was stopped.")),
      Ended::Interrupted => doubts.push(format!("{whose} was interrupted, for the runner ended.")),
    }
  }
  if open > 0 {
    doubts.push("The last turn is not over.".into());
  }
  doubts
}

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
        return false;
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

pub struct Called<'a> {
  pub agent: &'a str,
  pub helper: Option<u32>,
  pub tool: &'a str,
  pub meant: &'a str,
  id: &'a str,
  pub answer: Option<&'a ToolAnswer>,
}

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
        HelperNews::Woken(_) | HelperNews::Ended(_) => continue,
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
      Step::Text(_)
      | Step::TakenBack(_)
      | Step::Context(_)
      | Step::Usage(_)
      | Step::Session(_)
      | Step::Retry { .. }
      | Step::SumsUp(_) => {}
    }
  }
  calls
}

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

/// Codex 0.164.0 and Claude Code 2.1.312 have these beside our tools, and none of them can write.
const HARMLESS: [&str; 6] = [
  "DeferredToolPlaceholder",
  "list_mcp_resource_templates",
  "list_mcp_resources",
  "read_mcp_resource",
  "request_user_input",
  "wait",
];

/// `done` is false if the turn broke off: it may then not have got as far as its first request.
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
