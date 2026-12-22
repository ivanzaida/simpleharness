//! Whether every tool did its part. What holds for any chat, the [`verdict`](super::super::verdict) of all proofs says.

use simpleharness_link::chat::Entry;
use simpleharness_link::turn::ToolAnswer;

use super::super::verdict::{Offered, calls};
use super::task::{HANDOVER, Sign, Task};

/// What speaks against the agent, each a whole sentence. `text` gives what is in a file of the project now.
pub fn doubts(task: &Task, entries: &[Entry], text: impl Fn(&str) -> Option<String>) -> Vec<String> {
  let calls = calls(entries);
  // What a helper calls does not show that the agent itself can.
  let answers = |tool: &str| -> Vec<&ToolAnswer> {
    let its = calls.iter().filter(|call| call.helper.is_none() && call.meant == tool);
    its.filter_map(|call| call.answer).collect()
  };
  let signs = task.signs();
  let (used, unused): (Vec<_>, Vec<_>) = signs
    .iter()
    .map(|sign| (sign, answers(sign.tool)))
    .partition(|(_, answers)| !answers.is_empty());

  let mut doubts = Vec::new();
  if !unused.is_empty() {
    let unused: Vec<_> = unused.iter().map(|(sign, _)| format!("`{}`", sign.tool)).collect();
    doubts.push(format!("{} did not use {} itself.", task.agent, unused.join(", ")));
  }
  doubts.extend(used.iter().filter_map(|(sign, answers)| unsigned(sign, answers)));

  match text(HANDOVER) {
    None => doubts.push(format!("There is no `{HANDOVER}`.")),
    Some(handover) => {
      let missing = signs.iter().filter(|sign| sign.noted && !holds(&handover, &sign.gives));
      let missing: Vec<_> = missing
        .map(|sign| format!("`{}` of `{}`", sign.gives, sign.tool))
        .collect();
      if !missing.is_empty() {
        doubts.push(format!("In `{HANDOVER}` is missing: {}.", missing.join(", ")));
      }
    }
  }
  for (path, expected) in task.patched() {
    let found = text(&path).map(|text| text.replace('\r', ""));
    if found.is_none_or(|found| found.trim_end() != expected.trim_end()) {
      doubts.push(format!("`{path}` is not what the patch was to make of it."));
    }
  }
  doubts
}

/// Why none of its answers shows that this tool did what it was called for.
fn unsigned(sign: &Sign, answers: &[&ToolAnswer]) -> Option<String> {
  let Sign { tool, gives, .. } = sign;
  let good: Vec<_> = answers.iter().filter(|answer| !answer.failed).collect();
  if good.iter().any(|answer| holds(&answer.text, gives)) {
    return None;
  }
  let last = answers.last().map(|answer| answer.text.as_str()).unwrap_or_default();
  Some(if !good.is_empty() {
    format!("No answer of `{tool}` has `{gives}` in it.")
  } else if *tool == "web_search" && last.contains("refused this search") {
    "The search engine did not let a program search. It may want to know whether a person is there, and nothing here gets \
     around that. So this run does not show whether `web_search` works; try it again later."
      .into()
  } else {
    let said: String = last.chars().take(300).collect();
    format!(
      "`{tool}` was refused each time, the last time with: {}",
      said.replace('\n', " ")
    )
  })
}

/// Hexadecimal digits are the same in small letters.
fn holds(text: &str, word: &str) -> bool {
  text.to_lowercase().contains(&word.to_lowercase())
}

/// What a scripted model got to know too late: of the tools that it was offered at all, those that its first request did
/// not have.
pub fn late(agent: &str, first: &Offered, all: &Offered) -> Option<String> {
  let late = first.missing.iter().filter(|name| !all.missing.contains(name));
  let late: Vec<_> = late.map(|name| format!("`{name}`")).collect();
  (!late.is_empty()).then(|| {
    format!(
      "The first request of {agent} did not offer {}, and a later one did.",
      late.join(", ")
    )
  })
}
