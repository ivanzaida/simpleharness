use simpleharness_core::hands::{Way, Why};
use simpleharness_core::tools::log::Record;
use simpleharness_link::chat::{Entry, What};
use simpleharness_link::turn::{HelperNews, Step, take_back};

const TOOL: &str = "computer";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Counts {
  pub calls: usize,
  pub failed: usize,
  pub control: usize,
  pub message: usize,
  pub real: usize,
}

impl Counts {
  pub fn inputs(&self) -> usize {
    self.control + self.message + self.real
  }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tokens {
  pub all_input: u64,
  pub cached: u64,
  pub output: u64,
}

fn calls(log: &[Record]) -> impl Iterator<Item = &Record> {
  log
    .iter()
    .filter(|record| record.tool == TOOL && record.needed.is_none())
}

pub fn unfinished(log: &[Record]) -> Vec<&Record> {
  let mut unfinished: Vec<&Record> = Vec::new();
  for record in calls(log) {
    let is_its = |begun: &&Record| {
      (&begun.agent, &begun.helper_of, &begun.arguments) == (&record.agent, &record.helper_of, &record.arguments)
    };
    if record.begun {
      unfinished.push(record);
    } else if let Some(place) = unfinished.iter().position(is_its) {
      unfinished.remove(place);
    }
  }
  unfinished
}

pub fn counts(log: &[Record]) -> Counts {
  let mut counts = Counts::default();
  let over = calls(log).filter(|record| !record.begun);
  for record in over.chain(unfinished(log)) {
    counts.calls += 1;
    counts.failed += usize::from(record.failed || record.begun);
    for done in record.actions.iter().filter_map(|did| did.done) {
      *match done.way {
        Way::Control => &mut counts.control,
        Way::Message => &mut counts.message,
        Way::Real => &mut counts.real,
      } += 1;
    }
  }
  counts
}

fn steps(entries: &[Entry]) -> impl Iterator<Item = &Step> {
  entries.iter().filter_map(|entry| match &entry.what {
    What::Step(step) => Some(step),
    What::Helped(helped) => match &helped.what {
      HelperNews::Step(step) => Some(step),
      _ => None,
    },
    _ => None,
  })
}

/// `None` if the agent has not said it, as after a stop.
pub fn tokens(entries: &[Entry]) -> Option<Tokens> {
  steps(entries).fold(None, |all, step| {
    let Step::Usage(used) = step else { return all };
    let all: Tokens = all.unwrap_or_default();
    Some(Tokens {
      all_input: all.all_input + used.input,
      cached: all.cached + used.cached_input,
      output: all.output + used.output,
    })
  })
}

pub fn was_ended_by_esc(entries: &[Entry]) -> bool {
  let why = Why::Esc.to_string();
  steps(entries).any(|step| matches!(step, Step::ToolResult { answer, .. } if answer.text.contains(&why)))
}

pub fn last_answer(entries: &[Entry]) -> String {
  let mut text = String::new();
  for entry in entries {
    match &entry.what {
      What::Step(Step::Text(piece)) => text += piece,
      What::Step(Step::TakenBack(bytes)) => take_back(&mut text, &mut bytes.clone()),
      What::Step(Step::ToolCall(_)) => text.clear(),
      _ => {}
    }
  }
  text
}

#[cfg(test)]
mod tests {
  use serde_json::{Value, json};
  use simpleharness_core::hands::{Did, Done};
  use simpleharness_core::tools::{ToolAnswer, ToolCall};
  use simpleharness_link::turn::{Helped, Usage};

  use super::*;

  fn record(tool: &str, code: &str, begun: bool, failed: bool, ways: &[Way]) -> Record {
    let did = |way: &Way| Did {
      app: "Notepad".into(),
      what: "press 3".into(),
      done: Some(Done {
        way: *way,
        arrived: !failed,
      }),
    };
    let actions: Vec<_> = ways.iter().map(did).collect();
    serde_json::from_value(json!({
      "time": 0, "agent": "Codex", "tool": tool, "arguments": {"code": code}, "answer": "", "failed": failed, "begun": begun,
      "actions": actions,
    }))
    .unwrap()
  }

  fn chat(whats: impl IntoIterator<Item = What>) -> Vec<Entry> {
    let entry = |(number, what)| Entry {
      thinking_since: None,
      number,
      at: 0,
      what,
      pictures: Vec::new(),
      command: None,
      planned_by: None,
      was_planned: false,
    };
    (1..).zip(whats).map(entry).collect()
  }

  #[test]
  fn prove_computer_counts_a_call_once_and_reads_from_the_log_whether_it_failed() {
    let started = Did {
      app: "Notepad".into(),
      what: "start".into(),
      done: None,
    };
    let mut second = record("computer", "b", false, true, &[Way::Message, Way::Real]);
    second.actions.push(started);
    let decided = |tool: &str| Record {
      arguments: Value::Null,
      needed: Some("Notepad".into()),
      ..record(tool, "", true, false, &[])
    };
    let log = [
      record("computer", "a", true, false, &[]),
      decided("computer"),
      record("computer", "a", false, false, &[Way::Control, Way::Control]),
      record("computer", "b", true, false, &[]),
      decided("computer"),
      record("read_file", "c", false, true, &[]),
      record("browser", "d", true, false, &[]),
      decided("browser"),
      // The page was given a file with keys.
      record("browser", "[Left out]", false, false, &[]),
      second,
    ];
    let expected = Counts {
      calls: 2,
      failed: 1,
      control: 2,
      message: 1,
      real: 1,
    };
    assert_eq!(counts(&log), expected);
    assert!(unfinished(&log).is_empty());
  }

  #[test]
  fn prove_computer_waits_for_the_second_record_of_a_call_that_was_stopped() {
    let same = || record("computer", "a", true, false, &[]);
    let log = [same(), record("computer", "a", false, false, &[]), same()];
    assert_eq!(unfinished(&log), [&log[2]]);
    // The runner was gone before it came.
    let counts = counts(&log);
    assert_eq!((counts.calls, counts.failed), (2, 1));
  }

  #[test]
  fn prove_computer_reads_only_what_was_said_after_the_last_call() {
    let text = |text: &str| What::Step(Step::Text(text.into()));
    let call = || {
      What::Step(Step::ToolCall(ToolCall {
        id: "1".into(),
        tool: "computer".into(),
        arguments: json!({}),
      }))
    };
    let result = |text: &str| Step::ToolResult {
      id: "1".into(),
      answer: ToolAnswer::ok(text),
    };
    let said = chat([
      text("It could be 17:20. "),
      call(),
      What::Step(result("19:05")),
      text("It is 19"),
      What::Step(Step::TakenBack(2)),
      text("19:05."),
    ]);
    assert_eq!(last_answer(&said), "It is 19:05.");
    assert!(!was_ended_by_esc(&said));

    let helped = |step| {
      What::Helped(Helped {
        helper: 1,
        what: HelperNews::Step(step),
      })
    };
    let esc = format!("press 3 was done.\n{}", Why::Esc);
    assert!(was_ended_by_esc(&chat([call(), helped(result(&esc))])));

    let used = |input| {
      Step::Usage(Usage {
        input,
        cached_input: 10,
        output: 3,
        context_window: None,
      })
    };
    assert_eq!(tokens(&said), None);
    let all = tokens(&chat([What::Step(used(100)), helped(used(50))])).unwrap();
    assert_eq!((all.all_input, all.cached, all.output), (150, 20, 6));
  }
}
