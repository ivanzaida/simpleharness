use std::collections::HashMap;

use simpleharness_link::chat::{Entry, What};
use simpleharness_link::turn::{Helped, HelperNews, Step, take_back};

use super::words::retold;
use crate::conversation::woken::words as woken;

/// In bytes, some 30,000 tokens.
const MOST: usize = 120_000;
const MOST_OF_A_RESULT: usize = 4_000;
const MOST_OF_A_CALL: usize = 600;
const LEFT_OUT: &str = "(What came before this is left out, because it is too long.)";

/// Unlike what an agent is told, it has what the tools have said: that shows whether what the agent claims is so.
#[derive(Default)]
pub struct Transcript {
  agent: String,
  parts: Vec<Part>,
  helpers: HashMap<u32, String>,
}

#[derive(PartialEq)]
enum Of {
  Words,
  Else,
}

struct Part {
  who: String,
  text: String,
  of: Of,
}

impl Transcript {
  /// For one that does not begin where a turn does.
  pub fn with(agent: &str) -> Self {
    Self {
      agent: agent.to_owned(),
      ..Self::default()
    }
  }

  pub fn add(&mut self, entry: Entry) {
    let agent = self.agent.clone();
    match entry.what {
      What::Said(text) | What::SaidMeanwhile(text) => self.push("User", text, Of::Else),
      What::SentBy { script, text } => self.push(&format!("/{}", script.name), text, Of::Else),
      What::Begun(begun) => self.agent = begun.agent,
      What::Step(step) => self.hears(&agent, step),
      What::Helped(Helped { helper, what }) => match what {
        HelperNews::Begun { by, name, .. } => {
          let who = format!("{name}, a helper with {}", by.agent);
          _ = self.helpers.insert(helper, who);
        }
        HelperNews::Step(step) => {
          let who = self.helpers.get(&helper).cloned();
          self.hears(&who.unwrap_or_else(|| "A helper".into()), step);
        }
        _ => {}
      },
      What::Woken(all) | What::WokenMeanwhile(all) => {
        let told: Vec<_> = all.iter().map(woken::retold).collect();
        self.push("App", told.join("\n"), Of::Else);
      }
      What::Checked(checked) => self.push("App", retold(&checked), Of::Else),
      _ => {}
    }
  }

  fn hears(&mut self, who: &str, step: Step) {
    match step {
      Step::Text(piece) => match self
        .parts
        .last_mut()
        .filter(|last| last.who == who && last.of == Of::Words)
      {
        Some(last) => last.text.push_str(&piece),
        None => self.push(who, piece, Of::Words),
      },
      Step::TakenBack(mut bytes) => {
        let own = self.parts.iter_mut().rev().filter(|part| part.who == who);
        for part in own.take_while(|part| part.of == Of::Words) {
          take_back(&mut part.text, &mut bytes);
        }
      }
      Step::ToolCall(call) => {
        let used = format!("{} {}", call.tool, call.arguments);
        self.push(&format!("{who} calls"), both_ends(&used, MOST_OF_A_CALL), Of::Else);
      }
      Step::ToolResult { answer, .. } => {
        let how = if answer.failed { "This has failed:\n" } else { "" };
        let text = format!("{how}{}", both_ends(&answer.text, MOST_OF_A_RESULT));
        self.push(&format!("What {who} got back"), text, Of::Else);
      }
      _ => {}
    }
  }

  fn push(&mut self, who: &str, text: String, of: Of) {
    let who = who.to_owned();
    self.parts.push(Part { who, text, of });
  }

  pub fn told(self) -> String {
    self.told_within(MOST)
  }

  pub fn told_within(self, most: usize) -> String {
    let parts = self.parts.into_iter().filter(|part| !part.text.trim().is_empty());
    let written: Vec<_> = parts
      .map(|part| format!("[{}]\n{}", part.who, part.text.trim()))
      .collect();
    let mut room = most;
    let fit = written.iter().rev().take_while(|part| {
      let fits = part.len() <= room;
      room = room.saturating_sub(part.len());
      fits
    });
    let count = fit.count();
    let newest = written[written.len() - count..].join("\n\n");
    match (count, written.last()) {
      (all, _) if all == written.len() => newest,
      (0, Some(last)) => format!("{LEFT_OUT}\n\n{}", &last[last.ceil_char_boundary(last.len() - most)..]),
      _ => format!("{LEFT_OUT}\n\n{newest}"),
    }
  }
}

fn both_ends(text: &str, most: usize) -> String {
  if text.len() <= most {
    return text.to_owned();
  }
  let begin = &text[..text.floor_char_boundary(most / 3)];
  let end = &text[text.ceil_char_boundary(text.len() - most * 2 / 3)..];
  let left_out = text.len() - begin.len() - end.len();
  format!("{begin}\n[{left_out} bytes are left out here]\n{end}")
}

#[cfg(test)]
mod tests {
  use serde_json::json;
  use simpleharness_link::chat::Begun;
  use simpleharness_link::turn::{ToolAnswer, ToolCall};

  use super::*;

  fn told(all: Vec<What>) -> String {
    let mut transcript = Transcript::default();
    for (what, number) in all.into_iter().zip(1..) {
      transcript.add(Entry {
        thinking_since: None,
        number,
        at: 0,
        what,
        pictures: Vec::new(),
        planned_by: None,
        command: None,
      });
    }
    transcript.told()
  }

  fn begun() -> What {
    What::Begun(Begun {
      agent: "Codex".into(),
      account: "a".into(),
      model: None,
      effort: None,
    })
  }

  fn result(text: &str, failed: bool) -> What {
    What::Step(Step::ToolResult {
      id: "1".into(),
      answer: match failed {
        true => ToolAnswer::failed(text),
        false => ToolAnswer::ok(text),
      },
    })
  }

  #[test]
  fn goal_is_judged_from_what_was_said_and_what_the_tools_have_answered() {
    let text = |text: &str| What::Step(Step::Text(text.into()));
    let call = What::Step(Step::ToolCall(ToolCall {
      id: "1".into(),
      tool: "run_command".into(),
      arguments: json!({"command": "cargo test"}),
    }));
    let told = told(vec![
      What::Said("All tests pass".into()),
      begun(),
      text("I run "),
      text("themm"),
      What::Step(Step::TakenBack(1)),
      text("."),
      call,
      result("3 failed", true),
    ]);
    assert_eq!(
      told,
      "[User]\nAll tests pass\n\n[Codex]\nI run them.\n\n[Codex calls]\nrun_command {\"command\":\"cargo test\"}\n\n\
       [What Codex got back]\nThis has failed:\n3 failed"
    );
  }

  #[test]
  fn goal_is_judged_from_the_newest_if_it_is_too_long() {
    let long = "ä".repeat(MOST_OF_A_RESULT);
    let mut all = vec![What::Said("The first".into()), begun()];
    all.extend((0..100).map(|_| result(&long, false)));
    all.push(result("The last", false));
    let told = told(all);
    assert!(told.len() <= MOST + 1000, "{}", told.len());
    assert!(told.starts_with(LEFT_OUT));
    assert!(!told.contains("The first"));
    assert!(told.ends_with("The last"));
    assert!(super::Transcript::default().told().is_empty());
    let one = self::told(vec![What::Said("a".repeat(2 * MOST))]);
    assert_eq!(one.len(), LEFT_OUT.len() + 2 + MOST);
  }
}
