use std::collections::{BTreeMap, HashSet, VecDeque};
use std::iter;
use std::mem::take;
use std::sync::Arc;

use simpleharness_link::chat::What;
use simpleharness_link::turn::{Helped, HelperNews, Step, take_back};
use simpleharness_link::woken::Became;

use super::memory::{Cover, cover_news, cover_what_the_app_tells};
use crate::hidden::{Covered, Hidden};
use crate::question::Question;

#[derive(Default)]
pub(super) struct Masks {
  hidden: Option<Hidden>,
  by_helper: BTreeMap<Option<u32>, Writer>,
}

struct Writer {
  text: Stream,
  thought: Stream,
}

/// The end of a text that could be the beginning of a secret waits for what comes next.
struct Stream {
  hidden: Hidden,
  covered: Covered,
  cut_letter: Vec<u8>,
  /// Something else came behind this end, so it was shown or hidden, and a secret can still go on from it.
  last_end: Vec<u8>,
  comes_again: VecDeque<u8>,
  end_before_call: Vec<u8>,
  written_since_call: String,
  shown_since_call: String,
}

impl Stream {
  fn new(hidden: &Hidden) -> Self {
    Self::behind(hidden, Vec::new())
  }

  fn behind(hidden: &Hidden, before: Vec<u8>) -> Self {
    let mut stream = Self {
      hidden: hidden.clone(),
      covered: Covered::new(hidden.clone()),
      cut_letter: Vec::new(),
      last_end: Vec::new(),
      comes_again: VecDeque::new(),
      end_before_call: before.clone(),
      written_since_call: String::new(),
      shown_since_call: String::new(),
    };
    stream.goes_on_behind(before);
    stream
  }

  fn goes_on_behind(&mut self, end: Vec<u8>) {
    self.covered = Covered::new(self.hidden.clone());
    self.comes_again = end.iter().copied().collect();
    let out = self.covered.add(&end);
    self.cut_letter = self.without_what_was_shown(out);
    self.last_end = end;
  }

  fn without_what_was_shown(&mut self, mut out: Vec<u8>) -> Vec<u8> {
    let same = out
      .iter()
      .zip(&self.comes_again)
      .take_while(|(new, old)| new == old)
      .count();
    self.comes_again.drain(..same);
    out.drain(..same);
    if !out.is_empty() {
      self.comes_again.clear();
    }
    out
  }

  fn add(&mut self, piece: &str) -> String {
    if piece.is_empty() {
      return String::new();
    }
    self.last_end.clear();
    self.written_since_call.push_str(piece);
    let out = self.covered.add(piece.as_bytes());
    let out = self.without_what_was_shown(out);
    self.cut_letter.extend(out);
    let whole = match std::str::from_utf8(&self.cut_letter) {
      Err(error) if error.error_len().is_none() => error.valid_up_to(),
      _ => self.cut_letter.len(),
    };
    let half = self.cut_letter.split_off(whole);
    self.show(half)
  }

  fn end(&mut self) -> String {
    if self.covered.waiting() == self.last_end {
      return self.show(Vec::new());
    }
    let end = self.covered.waiting().to_vec();
    let out = self.covered.end();
    let out = self.without_what_was_shown(out);
    self.cut_letter.extend(out);
    let text = self.show(Vec::new());
    self.goes_on_behind(end);
    text
  }

  fn show(&mut self, half: Vec<u8>) -> String {
    let whole = std::mem::replace(&mut self.cut_letter, half);
    let text = String::from_utf8_lossy(&whole).into_owned();
    self.shown_since_call.push_str(&text);
    text
  }

  fn is_called(&mut self) {
    *self = Self::behind(&self.hidden, take(&mut self.last_end));
  }

  /// Counted in the bytes that the agent has written, not in those that are shown.
  fn take_back(&mut self, mut bytes: u64) -> (u64, String) {
    let new = Self::behind(&self.hidden, self.end_before_call.clone());
    let old = std::mem::replace(self, new);
    let mut written = old.written_since_call;
    take_back(&mut written, &mut bytes);
    let shown = self.add(&written);
    let letters = shown.chars().zip(old.shown_since_call.chars());
    let same = letters.take_while(|(new, old)| new == old);
    let same: usize = same.map(|(letter, _)| letter.len_utf8()).sum();
    (
      (old.shown_since_call.len() - same) as u64 + bytes,
      shown[same..].to_owned(),
    )
  }
}

impl Writer {
  fn new(hidden: &Hidden) -> Self {
    Self {
      text: Stream::new(hidden),
      thought: Stream::new(hidden),
    }
  }

  fn rest(&mut self) -> Vec<Step> {
    vec![Step::Thought(self.thought.end()), Step::Text(self.text.end())]
  }

  fn hear(&mut self, step: Step, hidden: &Hidden) -> Vec<Step> {
    match step {
      _ if is_nothing(&step) => Vec::new(),
      Step::Text(piece) => vec![Step::Thought(self.thought.end()), Step::Text(self.text.add(&piece))],
      Step::Thought(piece) => vec![Step::Text(self.text.end()), Step::Thought(self.thought.add(&piece))],
      Step::TakenBack(bytes) => {
        let (bytes, again) = self.text.take_back(bytes);
        let taken_back = (bytes > 0).then_some(Step::TakenBack(bytes));
        taken_back.into_iter().chain([Step::Text(again)]).collect()
      }
      Step::ToolCall(mut call) => {
        hidden.json(&mut call.arguments);
        let mut steps = self.rest();
        self.thought.is_called();
        self.text.is_called();
        steps.push(Step::ToolCall(call));
        steps
      }
      Step::SumsUp(_) => {
        let mut steps = self.rest();
        steps.push(step);
        steps
      }
      // Some repeat what the agent has written, such as its question.
      Step::ToolResult { id, mut answer } => {
        answer.text = hidden.text(answer.text);
        vec![Step::ToolResult { id, answer }]
      }
      // These can come in the middle of a text.
      Step::Context(_) | Step::Usage(_) | Step::Session(_) | Step::Retry { .. } => vec![step],
    }
  }
}

/// Two that differ only in a secret would both be the answer, and none could be picked together with the other.
fn tell_apart(label: &mut String, others: &mut HashSet<String>) {
  let numbered = (2..).map(|number: u32| format!("{label} ({number})"));
  if let Some(free) = iter::once(label.clone())
    .chain(numbered)
    .find(|label| !others.contains(label))
  {
    *label = free;
  }
  others.insert(label.clone());
}

/// With a part of its name hidden the message would start nothing once it is back in the box.
fn hidden_behind(name: &str, text: String, hidden: &Hidden) -> String {
  let begins = format!("/{name}");
  match text.split_once(&begins) {
    Some((before, behind)) if before.trim().is_empty() => {
      format!("{before}{begins}{}", hidden.text(behind.to_owned()))
    }
    _ => hidden.text(text),
  }
}

fn is_nothing(step: &Step) -> bool {
  matches!(step, Step::Text(text) | Step::Thought(text) if text.is_empty())
}

impl Masks {
  pub fn hides(&mut self, hidden: Hidden) {
    self.hidden = Some(hidden);
  }

  pub fn forget_what_is_written(&mut self) {
    self.by_helper.clear();
  }

  fn cover(&self) -> Option<Cover> {
    let hidden = self.hidden.clone()?;
    Some(Arc::new(move |text| hidden.text(text)))
  }

  pub fn text(&self, text: String) -> String {
    match &self.hidden {
      Some(hidden) => hidden.text(text),
      None => text,
    }
  }

  pub fn news(&self, of: &mut Became) {
    if let Some(cover) = self.cover() {
      cover_news(of, &cover);
    }
  }

  /// The answer is compared with what was asked, so both have to be hidden in the same way.
  pub fn question(&self, question: &mut Question) {
    let Some(hidden) = &self.hidden else { return };
    let hide = |text: &mut String| *text = hidden.text(take(text));
    match question {
      Question::Approval(asked) => asked.what.hides(hidden.clone()),
      Question::Choices(asked) => {
        for choice in &mut asked.what {
          hide(&mut choice.question);
          let mut labels = HashSet::new();
          for option in &mut choice.options {
            hide(&mut option.label);
            hide(&mut option.description);
            tell_apart(&mut option.label, &mut labels);
          }
        }
      }
      Question::Plan(asked) => [&mut asked.what.title, &mut asked.what.plan].into_iter().for_each(hide),
      Question::InPage(asked) => hide(&mut asked.what.words),
      Question::NewChat(asked) => [&mut asked.what.name, &mut asked.what.brief].into_iter().for_each(hide),
      Question::GoesOn(asked) => hide(&mut asked.what.title),
      Question::ToRun(_) | Question::OfScript(_) => {}
    }
  }

  pub fn with_ends_before(&mut self, mut what: What, is_of_agent: bool) -> Vec<What> {
    let Some((hidden, cover)) = self.hidden.clone().zip(self.cover()) else {
      return vec![what];
    };
    let (helper, step) = match what {
      What::Step(step) => (None, step),
      What::Helped(Helped {
        helper,
        what: HelperNews::Step(step),
      }) => (Some(helper), step),
      _ => {
        let mut entries = self.rest_before(&what);
        cover_what_the_app_tells(&mut what, &cover);
        match &mut what {
          What::Said(text) | What::SaidMeanwhile(text) if is_of_agent => *text = hidden.text(take(text)),
          What::Runs { name, text, .. } => *text = hidden_behind(name, take(text), &hidden),
          What::Helped(Helped {
            what: HelperNews::Begun { task, .. },
            ..
          }) => *task = hidden.text(take(task)),
          _ => {}
        }
        entries.push(what);
        return entries;
      }
    };
    let writer = self.by_helper.entry(helper).or_insert_with(|| Writer::new(&hidden));
    let steps = writer.hear(step, &hidden).into_iter();
    steps
      .filter(|step| !is_nothing(step))
      .map(|step| of(helper, step))
      .collect()
  }

  fn rest_before(&mut self, what: &What) -> Vec<What> {
    let (helper, is_over) = match what {
      What::Begun(_) | What::Ended(_) => (None, true),
      What::SaidMeanwhile(_) | What::WokenMeanwhile(_) | What::Compacts { .. } | What::Compacted(_) => (None, false),
      What::Helped(Helped { helper, what }) => match what {
        HelperNews::Begun { .. } | HelperNews::StoppedBy(_) | HelperNews::Ended(_) => (Some(*helper), true),
        HelperNews::Woken(_) | HelperNews::Read(_) => (Some(*helper), false),
        HelperNews::Stage(_) | HelperNews::Step(_) => return Vec::new(),
      },
      _ => return Vec::new(),
    };
    let rest = self.by_helper.get_mut(&helper).map(Writer::rest).unwrap_or_default();
    if is_over {
      self.by_helper.remove(&helper);
    }
    let rest = rest.into_iter().filter(|step| !is_nothing(step));
    rest.map(|step| of(helper, step)).collect()
  }
}

fn of(helper: Option<u32>, step: Step) -> What {
  match helper {
    Some(helper) => What::Helped(Helped {
      helper,
      what: HelperNews::Step(step),
    }),
    None => What::Step(step),
  }
}

#[cfg(test)]
mod tests {
  use serde_json::json;
  use simpleharness_link::turn::ToolCall;

  use super::*;
  use crate::secret::Secret;

  const SECRET: &str = "made-up/T\u{f6}ken.4711";

  fn masks() -> Masks {
    let hidden = Hidden::default();
    hidden.add_any(&Secret::new(SECRET));
    let mut masks = Masks::default();
    masks.hides(hidden);
    masks
  }

  fn text(piece: &str) -> Step {
    Step::Text(piece.into())
  }

  fn call() -> Step {
    Step::ToolCall(ToolCall {
      id: "a".into(),
      tool: "read_file".into(),
      arguments: json!({"path": SECRET}),
    })
  }

  fn shown(helper: Option<u32>, steps: impl IntoIterator<Item = Step>) -> (String, String, String) {
    let mut masks = masks();
    let ended = match helper {
      Some(helper) => What::Helped(Helped {
        helper,
        what: HelperNews::Ended(simpleharness_link::turn::Ended::Done),
      }),
      None => What::Ended(simpleharness_link::turn::Ended::Done),
    };
    let entries = steps.into_iter().map(|step| of(helper, step)).chain([ended]);
    let (mut texts, mut thoughts, mut left) = (String::new(), String::new(), String::new());
    for what in entries.flat_map(|what| masks.with_ends_before(what, false)) {
      let (of, step) = match what {
        What::Step(step) => (None, step),
        What::Helped(Helped {
          helper,
          what: HelperNews::Step(step),
        }) => (Some(helper), step),
        _ => continue,
      };
      assert_eq!(of, helper);
      match step {
        Step::Text(piece) => {
          texts += &piece;
          left += &piece;
        }
        Step::Thought(piece) => thoughts += &piece,
        Step::TakenBack(mut bytes) => {
          take_back(&mut left, &mut bytes);
          assert_eq!(bytes, 0);
        }
        Step::ToolCall(call) => {
          assert_eq!(call.arguments, json!({"path": "[hidden]"}));
          left += "|";
        }
        _ => {}
      }
    }
    (texts, thoughts, left)
  }

  fn splits(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.char_indices().map(|(at, _)| text.split_at(at))
  }

  #[test]
  fn secrets_an_agent_writes_are_masked_wherever_its_pieces_are_cut() {
    let said = format!("I take {SECRET}, made of made-up \u{f6}.");
    let is = "I take [hidden], made of made-up \u{f6}.";
    for helper in [None, Some(2)] {
      for (one, other) in splits(&said) {
        assert_eq!(shown(helper, [text(one), text(other)]).0, is, "{one}");
        let thoughts = [one, other].map(|piece| Step::Thought(piece.into()));
        assert_eq!(shown(helper, thoughts).1, is, "{one}");
        let between = [
          text(one),
          Step::Context(5),
          text(""),
          Step::Thought(String::new()),
          text(other),
        ];
        assert_eq!(shown(helper, between).0, is, "{one}");
      }
      let letters = said.chars().map(|letter| text(&letter.to_string()));
      assert_eq!(shown(helper, letters).0, is);
    }
  }

  #[test]
  fn name_of_a_command_stays_also_if_it_is_a_secret() {
    let hidden = Hidden::default();
    hidden.add_any(&Secret::new("deploy"));
    let is = |text: &str| hidden_behind("deploy", text.into(), &hidden);
    assert_eq!(is(" /deploy deploy now"), " /deploy [hidden] now");
    assert_eq!(is("deploy /deploy"), "[hidden] /[hidden]");
  }

  #[test]
  fn text_without_a_secret_waits_only_where_one_could_begin() {
    let mut masks = masks();
    let mut shows = |piece: &str| masks.with_ends_before(What::Step(text(piece)), false);
    assert_eq!(shows("I see a"), [What::Step(text("I see a"))]);
    assert_eq!(shows(" m"), [What::Step(text(" "))]);
    assert_eq!(shows("ap."), [What::Step(text("map."))]);
  }

  #[test]
  fn secrets_that_go_on_behind_something_else_are_not_shown() {
    for (one, other) in splits(SECRET) {
      for between in [call(), Step::Thought("Hm.".into())] {
        let (texts, ..) = shown(None, [text(one), between, text(other), text(" is it.")]);
        let seen = texts.replace("[hidden]", "");
        let seen = seen.strip_suffix(" is it.").expect("the rest");
        assert!(texts.contains("[hidden]"), "{one}: {texts}");
        assert!(one.starts_with(seen) && seen.len() < 9, "{one}: {texts}");
      }
    }
    let goes_on = |other: &str| shown(None, [text("Take made-up/T"), call(), text(other)]).2;
    assert_eq!(goes_on(" things."), "Take [hidden]| things.");
    assert_eq!(shown(None, [text("a m"), call(), text("b")]).2, "a m|b");
  }

  #[test]
  fn what_is_taken_back_is_counted_as_it_is_shown() {
    let all = format!("One {SECRET} two {SECRET}.");
    for (stays, goes) in splits(&all) {
      let taken_back = Step::TakenBack(goes.len() as u64);
      let steps = [text("First."), call(), text(&all), taken_back, text(goes)];
      assert_eq!(shown(None, steps).2, "First.|One [hidden] two [hidden].", "{stays}");
      let steps = [
        text(&all),
        Step::Thought("Hm.".into()),
        Step::TakenBack(goes.len() as u64),
        text(" End."),
      ];
      let left = shown(None, steps).2;
      assert!(!left.contains("ken.4711") && left.ends_with(" End."), "{stays}: {left}");
    }
  }
}
