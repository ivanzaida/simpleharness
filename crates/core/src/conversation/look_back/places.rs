use std::collections::HashMap;

use rusqlite::Connection;
use simpleharness_link::chat::{Begun, ChatId, Entry, Question, What};

use super::Words;
use crate::conversation::database::raw;
use crate::conversation::history::answered;
use crate::conversation::kind::name_and_rest;
use crate::helpers::models::agent_name;
use crate::tools::chat_history::NAME;

/// What somebody has said without doing anything between, or a call with its answer. They are counted from 1, and as entries
/// only come behind the others, each keeps its number.
pub(super) struct Place {
  pub kind: Kind,
  pub helper: Option<u32>,
  pub agent: String,
  pub rows: Vec<u64>,
  /// By a cheap look, so what is told of it need not have the words.
  pub may_have_all: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
  Text,
  Call,
  Whole,
}

#[derive(Default)]
struct Speaker {
  agent: String,
  text: Option<(usize, String)>,
  /// By the id as it stands in the JSON. A later turn can have the same one again.
  calls: HashMap<String, Call>,
}

#[derive(Clone, Copy)]
struct Call {
  place: usize,
  found: u32,
  is_look_back: bool,
}

struct Places<'a> {
  of: Option<u32>,
  words: &'a Words,
  all: Vec<Place>,
  speakers: HashMap<Option<u32>, Speaker>,
  questions: HashMap<u64, Question>,
  sums_up: String,
}

/// To read each entry of a long chat as JSON takes seconds, so this looks only at how each begins.
pub(super) fn places(look: &Connection, chat: ChatId, of: Option<u32>, words: &Words) -> rusqlite::Result<Vec<Place>> {
  let mut places = Places {
    of,
    words,
    all: Vec::new(),
    speakers: HashMap::new(),
    questions: HashMap::new(),
    sums_up: String::new(),
  };
  raw(look, chat, 0, |number, entry| {
    places.add(number, entry);
    true
  })?;
  let speakers: Vec<_> = places.speakers.keys().copied().collect();
  speakers.into_iter().for_each(|speaker| places.has_said_all(speaker));
  Ok(places.all)
}

impl Places<'_> {
  fn add(&mut self, number: u64, entry: &str) {
    let (_, what) = entry.split_once(r#""what":"#).unwrap_or_default();
    let (name, rest) = name_and_rest(what);
    if name == "helped" {
      return self.add_helped(number, rest);
    }
    if self.of.is_some() {
      return;
    }
    match name {
      "step" => self.add_step(number, None, rest),
      "said" | "said_meanwhile" | "sent_by" | "woken" | "woken_meanwhile" | "checked" => {
        self.add_whole(number, None, rest)
      }
      "begun" => {
        self.has_said_all(None);
        self.speaker(None).agent = agent(rest);
      }
      "ended" => self.add_end(number, None, rest),
      "compacts" => {
        let ("by", by) = name_and_rest(rest) else { return };
        self.sums_up = agent(by);
      }
      "compacted" if name_and_rest(rest).0 == "done" => {
        self.add_whole(number, None, rest);
        let sums_up = self.sums_up.clone();
        self.all.last_mut().expect("just added").agent = sums_up;
      }
      "asked" => {
        let is_told = |kind: &&str| rest.contains(&format!(r#""question":{{"{kind}":"#));
        if ["choices", "plan", "in_page"].iter().any(is_told)
          && let Ok(Entry {
            what: What::Asked { question, .. },
            ..
          }) = serde_json::from_str(entry)
        {
          self.questions.insert(number, question);
        }
      }
      "answered" => {
        let Ok(Entry {
          what: What::Answered { question, reply },
          ..
        }) = serde_json::from_str(entry)
        else {
          return;
        };
        let asked = self.questions.remove(&question);
        let rows = asked.is_some().then_some(question);
        if let Some(words) = answered(asked, reply) {
          let may_have_all = self.words.are_all_in(&words);
          self.has_said_all(None);
          let place = self.put(Kind::Whole, number, None, may_have_all);
          self.all[place].rows.splice(..0, rows);
        }
      }
      _ => {}
    }
  }

  fn add_helped(&mut self, number: u64, helped: &str) {
    let ("helper", rest) = name_and_rest(helped) else {
      return;
    };
    let Some((helper, what)) = rest.split_once(r#","what":"#) else {
      return;
    };
    let Ok(helper) = helper.parse() else { return };
    if self.of.is_some_and(|of| of != helper) {
      return;
    }
    let speaker = Some(helper);
    let (name, rest) = name_and_rest(what);
    match name {
      "begun" => {
        if let ("by", by) = name_and_rest(rest) {
          self.speaker(speaker).agent = agent(by);
        }
        self.add_whole(number, speaker, rest);
      }
      "step" => self.add_step(number, speaker, rest),
      "woken" | "read" => self.add_whole(number, speaker, rest),
      "ended" => self.add_end(number, speaker, rest),
      _ => {}
    }
  }

  fn add_step(&mut self, number: u64, speaker: Option<u32>, step: &str) {
    let (name, rest) = name_and_rest(step);
    match name {
      "text" => self.add_text(number, speaker, rest),
      "taken_back" => {
        if let Some((place, _)) = self.speaker(speaker).text {
          self.all[place].rows.push(number);
          // What the words were found in can be gone, and what is left can have come together to other words.
          self.all[place].may_have_all = true;
        }
      }
      "tool_call" => {
        self.has_said_all(speaker);
        let Some((id, call)) = parted(rest, r#"{"id":"#, r#","tool":"#) else {
          return;
        };
        let (tool, arguments) = call.split_once(r#","arguments":"#).unwrap_or((call, ""));
        let is_look_back = tool.trim_matches('"') == NAME;
        let found = match is_look_back {
          true => 0,
          false => self.words.found_in(tool) | self.words.found_in(arguments),
        };
        let place = self.put(Kind::Call, number, speaker, !is_look_back && self.words.are_all(found));
        let call = Call {
          place,
          found,
          is_look_back,
        };
        self.speaker(speaker).calls.insert(id.into(), call);
      }
      "tool_result" => {
        let Some((id, answer)) = parted(rest, r#"{"id":"#, r#","answer":"#) else {
          return;
        };
        let (answer, _) = answer.split_once(r#"","failed":"#).unwrap_or((answer, ""));
        let found = self
          .words
          .found_in(answer.strip_prefix(r#"{"text":""#).unwrap_or(answer));
        let Some(call) = self.speaker(speaker).calls.get_mut(id) else {
          self.put(Kind::Call, number, speaker, self.words.are_all(found));
          return;
        };
        call.found |= found;
        let Call {
          place,
          found,
          is_look_back,
        } = *call;
        self.all[place].rows.push(number);
        self.all[place].may_have_all = !is_look_back && self.words.are_all(found);
      }
      _ => {}
    }
  }

  fn add_text(&mut self, number: u64, speaker: Option<u32>, text: &str) {
    let text = text.strip_prefix('"').unwrap_or(text);
    let text = &text[..text.rfind('"').unwrap_or(text.len())];
    let is_searched = self.words.are_there();
    if let Some((place, said)) = &mut self.speaker(speaker).text {
      if is_searched {
        said.push_str(text);
      }
      let place = *place;
      self.all[place].rows.push(number);
      return;
    }
    let place = self.put(Kind::Text, number, speaker, false);
    let said = if is_searched { text.into() } else { String::new() };
    self.speaker(speaker).text = Some((place, said));
  }

  fn add_end(&mut self, number: u64, speaker: Option<u32>, ended: &str) {
    match ended.starts_with(r#""done""#) {
      true => self.has_said_all(speaker),
      false => self.add_whole(number, speaker, ended),
    }
  }

  fn add_whole(&mut self, number: u64, speaker: Option<u32>, what: &str) {
    self.has_said_all(speaker);
    self.put(
      Kind::Whole,
      number,
      speaker,
      self.words.are_all(self.words.found_in(what)),
    );
  }

  fn put(&mut self, kind: Kind, number: u64, helper: Option<u32>, may_have_all: bool) -> usize {
    let agent = self.speaker(helper).agent.clone();
    self.all.push(Place {
      kind,
      helper,
      agent,
      rows: vec![number],
      may_have_all,
    });
    self.all.len() - 1
  }

  fn speaker(&mut self, speaker: Option<u32>) -> &mut Speaker {
    self.speakers.entry(speaker).or_default()
  }

  fn has_said_all(&mut self, speaker: Option<u32>) {
    if let Some((place, said)) = self.speaker(speaker).text.take() {
      self.all[place].may_have_all |= self.words.are_all(self.words.found_in(&said));
    }
  }
}

fn parted<'a>(json: &'a str, begins: &str, then: &str) -> Option<(&'a str, &'a str)> {
  json.strip_prefix(begins)?.split_once(then)
}

fn agent(by: &str) -> String {
  let begun = serde_json::Deserializer::from_str(by).into_iter::<Begun>().next();
  begun
    .and_then(Result::ok)
    .map(|by| agent_name(&by.agent, None))
    .unwrap_or_default()
}
