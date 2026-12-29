use std::collections::HashMap;
use std::mem::take;

use simpleharness_link::chat::{Entry, What};
use simpleharness_link::turn::{Helped, HelperNews, Step, take_back};

use super::words::retold;
use crate::conversation::memory::{Cover, covered_entry};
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
  most_of_a_result: Option<usize>,
  cover: Option<Cover>,
}

#[derive(PartialEq)]
enum Of {
  Person,
  Words,
  Else,
}

struct Part {
  who: String,
  helper: Option<u32>,
  text: String,
  of: Of,
}

impl Transcript {
  pub fn with(agent: &str, most_of_a_result: usize, cover: Cover) -> Self {
    Self {
      agent: agent.to_owned(),
      most_of_a_result: Some(most_of_a_result),
      cover: Some(cover),
      ..Self::default()
    }
  }

  pub fn add(&mut self, entry: Entry) {
    // Before anything is cut, for half a secret is not found.
    let entry = match &self.cover {
      Some(cover) => covered_entry(&entry, cover),
      None => Some(entry),
    };
    let Some(entry) = entry else { return };
    let agent = self.agent.clone();
    let of = if entry.planned_by.is_none() {
      Of::Person
    } else {
      Of::Else
    };
    match entry.what {
      What::Said(text) | What::SaidMeanwhile(text) => self.push("User", text, of),
      What::SentBy { script, text } => self.push(&format!("/{}", script.name), text, Of::Else),
      What::Begun(begun) => self.agent = begun.agent,
      What::Step(step) => self.hears(&agent, None, step),
      What::Helped(Helped { helper, what }) => match what {
        HelperNews::Begun { by, name, .. } => {
          let who = format!("{name}, a helper with {}", by.agent);
          _ = self.helpers.insert(helper, who);
        }
        HelperNews::Step(step) => {
          let who = self.helpers.get(&helper).cloned();
          self.hears(&who.unwrap_or_else(|| "A helper".into()), Some(helper), step);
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

  fn hears(&mut self, who: &str, helper: Option<u32>, step: Step) {
    match step {
      Step::Text(piece) => match self
        .parts
        .last_mut()
        .filter(|last| last.who == who && last.helper == helper && last.of == Of::Words)
      {
        Some(last) => last.text.push_str(&piece),
        None => self.parts.push(Part {
          who: who.to_owned(),
          helper,
          text: piece,
          of: Of::Words,
        }),
      },
      Step::TakenBack(mut bytes) => {
        let own = self
          .parts
          .iter_mut()
          .rev()
          .filter(|part| part.who == who && part.helper == helper);
        for part in own.take_while(|part| part.of == Of::Words) {
          take_back(&mut part.text, &mut bytes);
        }
      }
      Step::ToolCall(call) => {
        // Once more, for the names in the arguments are not covered yet.
        let used = self.covered(format!("{} {}", call.tool, call.arguments));
        self.push(&format!("{who} calls"), both_ends(&used, MOST_OF_A_CALL), Of::Else);
      }
      Step::ToolResult { answer, .. } => {
        let most = self.most_of_a_result.unwrap_or(MOST_OF_A_RESULT);
        let how = if answer.failed { "This has failed:\n" } else { "" };
        let text = format!("{how}{}", both_ends(&answer.text, most));
        self.push(&format!("What {who} got back"), text, Of::Else);
      }
      _ => {}
    }
  }

  fn push(&mut self, who: &str, text: String, of: Of) {
    let who = who.to_owned();
    self.parts.push(Part {
      who,
      helper: None,
      text,
      of,
    });
  }

  pub fn told(self) -> String {
    let written: Vec<_> = self.said().map(|part| part.written()).collect();
    newest(&written, MOST)
  }

  pub fn told_with_last_of_person(self, most: usize) -> String {
    let mut said: Vec<_> = self.said().collect();
    let Some(at) = said.iter().rposition(|part| part.of == Of::Person) else {
      let written: Vec<_> = said.iter().map(Part::written).collect();
      return newest(&written, most);
    };
    said[at].text = both_ends(said[at].text.trim(), most / 4);
    let written: Vec<_> = said.iter().map(Part::written).collect();
    let (last, behind) = (&written[at], &written[at + 1..]);
    let room = most.saturating_sub(last.len());
    match behind.iter().map(String::len).sum::<usize>() <= room {
      true => newest(&written, most),
      false => format!("{last}\n\n{}", newest(behind, room)),
    }
  }

  fn covered(&self, text: String) -> String {
    match &self.cover {
      Some(cover) => cover(text),
      None => text,
    }
  }

  fn cover_all(&mut self) {
    let Some(cover) = self.cover.clone() else { return };
    let mut streams: HashMap<(Option<u32>, &str), Vec<usize>> = HashMap::new();
    for (at, part) in self.parts.iter().enumerate().filter(|(_, part)| part.of == Of::Words) {
      streams.entry((part.helper, &part.who)).or_default().push(at);
    }
    let streams: Vec<_> = streams.into_values().collect();
    for places in streams {
      let mut texts: Vec<_> = places.iter().map(|at| take(&mut self.parts[*at].text)).collect();
      cover_stream(&mut texts, &cover);
      for (at, text) in places.into_iter().zip(texts) {
        self.parts[at].text = text;
      }
    }
    for part in &mut self.parts {
      part.who = cover(take(&mut part.who));
      if part.of != Of::Words {
        part.text = cover(take(&mut part.text));
      }
    }
  }

  fn said(mut self) -> impl Iterator<Item = Part> {
    self.cover_all();
    self.parts.into_iter().filter(|part| !part.text.trim().is_empty())
  }
}

impl Part {
  fn written(&self) -> String {
    format!("[{}]\n{}", self.who, self.text.trim())
  }
}

/// Others can have said something between two of these texts, so a secret can go over several of them. It then stands where it ends.
fn cover_stream(texts: &mut [String], cover: &Cover) {
  let joined = texts.concat();
  let covered = cover(joined.clone());
  if covered == joined {
    return;
  }
  let each: Vec<_> = texts.iter().map(|text| cover(text.clone())).collect();
  if each.concat() == covered {
    texts.clone_from_slice(&each);
    return;
  }
  let is_between_secrets = |at: &usize| {
    let (before, behind) = texts.split_at(*at);
    cover(before.concat()) + &cover(behind.concat()) == covered
  };
  let mut places: Vec<_> = (1..texts.len()).collect();
  places.sort_by_key(|at| at.abs_diff(texts.len() / 2));
  match places.into_iter().find(is_between_secrets) {
    Some(at) => {
      let (before, behind) = texts.split_at_mut(at);
      cover_stream(before, cover);
      cover_stream(behind, cover);
    }
    None => {
      texts.fill(String::new());
      if let Some(last) = texts.last_mut() {
        *last = covered;
      }
    }
  }
}

fn newest(written: &[String], most: usize) -> String {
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
  use std::sync::Arc;

  use serde_json::json;
  use simpleharness_link::chat::Begun;
  use simpleharness_link::goal::{By, Checked};
  use simpleharness_link::turn::{ToolAnswer, ToolCall};

  use super::super::words::LONGEST_RETOLD;
  use super::*;

  fn told(all: Vec<What>) -> String {
    let mut transcript = Transcript::default();
    for (what, number) in all.into_iter().zip(1..) {
      transcript.add(entry(number, what));
    }
    transcript.told()
  }

  fn entry(number: u64, what: What) -> Entry {
    Entry {
      thinking_since: None,
      number,
      at: 0,
      what,
      pictures: Vec::new(),
      planned_by: None,
      command: None,
    }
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

  #[test]
  fn suggestion_has_no_piece_of_a_secret_that_was_cut_or_came_in_pieces() {
    let secret = "made-up/Value.4711";
    let hides = Arc::new(move |text: String| text.replace(secret, "[hidden]"));
    let text = |text: &str| Step::Text(text.into());
    let (begins, ends) = secret.split_at(7);
    let helped = |step| {
      What::Helped(Helped {
        helper: 1,
        what: HelperNews::Step(step),
      })
    };
    // A result keeps its first 200 bytes and its last 400.
    let result =
      |before: usize, after: usize| result(&format!("{}{secret}{}", "a".repeat(before), "b".repeat(after)), false);
    let call = Step::ToolCall(ToolCall {
      id: "1".into(),
      tool: "run".into(),
      arguments: json!({"command": format!("{}{secret}{}", "a".repeat(170), "b".repeat(700))}),
    });
    let all = [
      What::Said(format!("Take {secret}.")),
      result(190, 700),
      result(700, 390),
      What::Step(call),
      What::Step(text(&format!("It is {begins}"))),
      helped(text(begins)),
      What::Step(text(&format!("{ends}. "))),
      helped(text(ends)),
      What::Checked(Checked {
        condition: "It works".into(),
        by: By::Model {
          name: "Codex".into(),
          tokens: 0,
        },
        holds: false,
        said: format!("{}{secret}", "a".repeat(LONGEST_RETOLD - 9)),
        took: 0,
      }),
      What::Step(text("Done.")),
    ];
    let mut transcript = Transcript::with("Codex", 600, hides);
    for (what, number) in all.into_iter().zip(1..) {
      transcript.add(entry(number, what));
    }
    let told = transcript.told_with_last_of_person(16_000);
    for piece in [begins, ends, "4711", "made"] {
      assert!(!told.contains(piece), "{piece}\n\n{told}");
    }
    assert!(told.starts_with("[User]\nTake [hidden]."), "{told}");
    assert!(told.contains("It is [hidden].") && told.ends_with("Done."), "{told}");
  }

  #[test]
  fn suggestion_knows_the_last_words_of_the_person_whatever_came_after() {
    let most = 16_000;
    let long = "ä".repeat(MOST_OF_A_RESULT);
    let told = |said: &str, results: usize| {
      let mut transcript = Transcript::with("Codex", 600, Arc::new(|text| text));
      let results = (0..results).map(|_| result(&long, false));
      let all = [What::Said("The first".into()), What::Said(said.into())];
      for what in all
        .into_iter()
        .chain(results)
        .chain([What::Step(Step::Text("Done.".into()))])
      {
        transcript.add(entry(1, what));
      }
      transcript.told_with_last_of_person(most)
    };
    let short = told("Mach weiter", 4);
    assert!(
      short.starts_with("[User]\nThe first\n\n[User]\nMach weiter\n\n[What Codex got back]"),
      "{short}"
    );
    for said in ["Mach weiter".to_owned(), format!("Mach weiter{}", "a".repeat(2 * most))] {
      let long = told(&said, 100);
      assert!(
        long.starts_with("[User]\nMach weiter") && long.ends_with("[Codex]\nDone."),
        "{long}"
      );
      assert!(long.contains(LEFT_OUT) && !long.contains("The first"));
      assert!(long.len() <= most + 1000, "{}", long.len());
    }
  }
}
