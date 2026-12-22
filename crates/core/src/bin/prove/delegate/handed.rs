//! Whether work was handed on, and went on while no window was there.

use simpleharness_core::tools::log::Record;
use simpleharness_link::chat::Entry;

use super::super::verdict::{Evidence, calls};
use super::whole;

/// How much of what a helper said is looked for in the answer that its agent got. The runner leaves out the middle of a
/// long one, but not so near to the beginning.
const COMPARED: usize = 16 * 1024;

/// All that there is to see afterwards.
pub struct Handed<'a> {
  pub agent: &'a str,
  pub helper: &'a str,
  /// What the person said.
  pub message: &'a str,
  /// With the chat as the next window heard it.
  pub seen: Evidence<'a>,
  /// What the window heard that was ended.
  pub heard: &'a [Entry],
  /// What the next one heard when it looked a second time.
  pub again: &'a [Entry],
  /// How many records the log had when the one window was gone, and when the next one came.
  pub alone: [usize; 2],
}

impl Handed<'_> {
  pub fn doubts(&self) -> Vec<String> {
    let (agent, helper) = (self.agent, self.helper);
    let (entries, log) = (self.seen.entries, self.seen.log);
    let mut doubts = whole::doubts(&self.seen, &[(self.message, agent)]);
    let calls = calls(entries);
    let delegated = calls
      .iter()
      .filter(|call| call.tool == "delegate" && call.agent == agent);
    // One that failed came to nothing: no helper has done the task to its end.
    let answers: Vec<_> = delegated
      .filter_map(|call| call.answer.filter(|answer| !answer.failed))
      .collect();
    let mut helped = calls.iter().filter(|call| call.helper.is_some());
    if answers.is_empty() || !helped.any(|call| call.agent == helper) {
      doubts.push(format!("{agent} has handed nothing on to {helper}."));
    } else {
      let [from, to] = self.alone;
      let worked = worked(log.get(from..to).unwrap_or_default());
      let idle = [helper, agent].into_iter().zip(worked).filter(|(_, worked)| !worked);
      doubts
        .extend(idle.map(|(who, _)| format!("The tool log shows nothing that {who} did while no window was there.")));
    }
    let parts = whole::parts(entries);
    let done: Vec<_> = parts
      .iter()
      .filter(|part| part.helper.is_some() && part.is_done)
      .collect();
    if done.len() > answers.len() {
      doubts.push(format!(
        "Helpers have done {} tasks, and {agent} has handed on {}.",
        done.len(),
        answers.len()
      ));
    }
    let answers: Vec<_> = answers.iter().map(|answer| in_one_line(&answer.text)).collect();
    for part in done {
      let words = in_one_line(&part.last_words());
      let compared = &words[..words.floor_char_boundary(COMPARED)];
      if !answers.iter().any(|answer| answer.contains(compared)) {
        doubts.push(format!(
          "What {} said at the end as a helper is not what {agent} was told.",
          part.agent
        ));
      }
    }
    doubts.extend(whole::goes_on(self.heard, entries));
    doubts.extend(whole::is_same(entries, self.again));
    doubts
  }
}

/// For comparing: a program may break the lines of a text anew.
fn in_one_line(text: &str) -> String {
  text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether the helper has called something in this part of the tool log, and after its work the agent.
pub fn worked(part: &[Record]) -> [bool; 2] {
  let mut over = part.iter().filter(|record| !record.begun);
  let helper = over.clone().any(|record| record.helper_of.is_some());
  let is_done = |record: &Record| record.tool == "delegate" && record.helper_of.is_none();
  let agent = over.any(is_done) && over.any(|record| record.helper_of.is_none());
  [helper, agent]
}
