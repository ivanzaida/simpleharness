use simpleharness_core::tools::log::Record;
use simpleharness_link::chat::Entry;

use super::super::verdict::{Evidence, calls};
use super::whole;

pub struct Handed<'a> {
  pub agent: &'a str,
  pub helper: &'a str,
  pub message: &'a str,
  pub seen: Evidence<'a>,
  pub heard: &'a [Entry],
  pub again: &'a [Entry],
  /// How long the log was when the one window was gone, and when the next one came.
  pub alone: [usize; 2],
}

impl Handed<'_> {
  pub fn doubts(&self) -> Vec<String> {
    let (agent, helper) = (self.agent, self.helper);
    let (entries, log) = (self.seen.entries, self.seen.log);
    let mut doubts = whole::doubts(&self.seen, &[(self.message, agent)]);
    let calls = calls(entries);
    let mut delegated = calls
      .iter()
      .filter(|call| call.tool == "delegate" && call.agent == agent);
    let is_handed_on = delegated.any(|call| call.answer.is_some_and(|answer| !answer.failed));
    let mut helped = calls.iter().filter(|call| call.helper.is_some());
    if !is_handed_on || !helped.any(|call| call.agent == helper) {
      doubts.push(format!("{agent} has handed nothing on to {helper}."));
    } else {
      let [from, to] = self.alone;
      let worked = worked(log.get(from..to).unwrap_or_default());
      let idle = [helper, agent].into_iter().zip(worked).filter(|(_, worked)| !worked);
      doubts
        .extend(idle.map(|(who, _)| format!("The tool log shows nothing that {who} did while no window was there.")));
    }
    doubts.extend(whole::goes_on(self.heard, entries));
    doubts.extend(whole::is_same(entries, self.again));
    doubts
  }
}

pub fn worked(part: &[Record]) -> [bool; 2] {
  let mut over = part.iter().filter(|record| !record.begun);
  let helper = over.clone().any(|record| record.helper_of.is_some());
  let is_done = |record: &Record| record.tool == "delegate" && record.helper_of.is_none();
  let agent = over.any(is_done) && over.any(|record| record.helper_of.is_none());
  [helper, agent]
}
