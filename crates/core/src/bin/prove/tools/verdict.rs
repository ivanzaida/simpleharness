//! Whether every tool did its part. What holds for any chat, the [`verdict`](super::super::verdict) of all proofs says.

use std::collections::BTreeSet;

use simpleharness_core::tools::log::{KEPT_ANSWER, Record};
use simpleharness_link::chat::Entry;
use simpleharness_link::turn::ToolAnswer;

use super::super::verdict::{Offered, calls};
use super::task::{HANDOVER, Sign, Task};

/// What speaks against the agent, each a whole sentence. `text` gives what is in a file of the project now.
pub fn doubts(task: &Task, entries: &[Entry], log: &[Record], text: impl Fn(&str) -> Option<String>) -> Vec<String> {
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
  let (good, bad): (Vec<_>, Vec<_>) = used
    .iter()
    .map(|(sign, answers)| (*sign, unsigned(sign, answers)))
    .partition(|(_, doubt)| doubt.is_none());
  doubts.extend(bad.into_iter().filter_map(|(_, doubt)| doubt));
  doubts.extend(called_otherwise(task, log, good.into_iter().map(|(sign, _)| sign)));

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

/// Those that worked, but not in the way that they are to be called. Only the log tells one way from the other: the chat
/// shows the tool that is meant.
fn called_otherwise<'a>(task: &Task, log: &[Record], signs: impl Iterator<Item = &'a Sign>) -> Vec<String> {
  let worked = |sign: &Sign| {
    let mut its = log.iter().filter(|record| {
      let is_done = !record.begun && !record.failed && record.helper_of.is_none();
      is_done && record.tool == sign.tool && record.through_call_tool == (sign.called() != sign.tool)
    });
    // The log keeps the beginning of an answer. What is behind that, the chat has shown.
    its.any(|record| holds(&record.answer, &sign.gives) || record.answer.len() + 4 > KEPT_ANSWER)
  };
  let (by_name, found): (Vec<_>, Vec<_>) = signs
    .filter(|sign| !worked(sign))
    .partition(|sign| sign.called() == sign.tool);
  let mut doubts = Vec::new();
  if !by_name.is_empty() {
    let names: Vec<_> = by_name.iter().map(|sign| format!("`{}`", sign.tool)).collect();
    doubts.push(format!(
      "{} did not call {} by the tool's own name and get what it should.",
      task.agent,
      names.join(", ")
    ));
  }
  doubts.extend(found.iter().map(|sign| {
    format!(
      "{} did not use `{}`: it called `{}` as if that were offered.",
      task.agent,
      sign.called(),
      sign.tool
    )
  }));
  doubts
}

/// What a scripted model was to read in the answers of the tools and did not, from [`told`](super::super::fake::told).
/// The script knows all the words from the start, so they stand in the handover also if every answer was lost on its way.
pub fn untold(task: &Task, told: &BTreeSet<(String, String)>) -> Option<String> {
  let was_told = |sign: &Sign| {
    let mut its = told.iter().filter(|(tool, _)| tool == sign.called());
    its.any(|(_, text)| holds(text, &sign.gives))
  };
  let signs = task.signs();
  let untold: Vec<_> = signs
    .iter()
    .filter(|sign| !was_told(sign))
    .map(|sign| match sign.gives.as_str() {
      "" => format!("an answer of `{}`", sign.called()),
      gives => format!("`{gives}` of `{}`", sign.called()),
    })
    .collect();
  (!untold.is_empty()).then(|| format!("The model of {} never got to read: {}.", task.agent, untold.join(", ")))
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
  } else if *tool == "web_search" && answers.iter().any(|answer| answer.text.contains("refused this search")) {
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
