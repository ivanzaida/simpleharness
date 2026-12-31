use std::collections::BTreeMap;
use std::mem::take;
use std::sync::Arc;

use simpleharness_link::chat::What;
use simpleharness_link::turn::{Helped, HelperNews, Step, take_back};
use simpleharness_link::woken::Became;

use super::memory::{Cover, cover_news, cover_what_the_app_tells};
use crate::hidden::{Covered, Hidden};
use crate::question::Question;

/// Whatever an agent writes goes through here before the chat shows or keeps it.
#[derive(Default)]
pub(super) struct Masks {
  hidden: Option<Hidden>,
  /// By the helper that writes, or `None` for the agent of the chat.
  writers: BTreeMap<Option<u32>, Writer>,
}

struct Writer {
  text: Stream,
  thought: Stream,
}

/// The end of a text that could be the beginning of a secret waits for what comes next.
struct Stream {
  hidden: Hidden,
  covered: Covered,
  /// The beginning of a letter that was cut.
  half: Vec<u8>,
  /// Since the last call, as the agent has written it and as it is shown: what it takes back is counted in its own bytes.
  written: String,
  shown: String,
}

impl Stream {
  fn new(hidden: &Hidden) -> Self {
    Self {
      hidden: hidden.clone(),
      covered: Covered::new(hidden.clone()),
      half: Vec::new(),
      written: String::new(),
      shown: String::new(),
    }
  }

  fn add(&mut self, piece: &str) -> String {
    self.written.push_str(piece);
    self.half.extend(self.covered.add(piece.as_bytes()));
    let whole = match std::str::from_utf8(&self.half) {
      Err(error) if error.error_len().is_none() => error.valid_up_to(),
      _ => self.half.len(),
    };
    let half = self.half.split_off(whole);
    self.show(half)
  }

  fn end(&mut self) -> String {
    self.half.extend(self.covered.end());
    self.show(Vec::new())
  }

  fn show(&mut self, half: Vec<u8>) -> String {
    let whole = std::mem::replace(&mut self.half, half);
    let text = String::from_utf8_lossy(&whole).into_owned();
    self.shown.push_str(&text);
    text
  }

  /// How much of what is shown goes, and what then stands there again.
  fn take_back(&mut self, mut bytes: u64) -> (u64, String) {
    let before = std::mem::replace(self, Self::new(&self.hidden));
    let mut written = before.written;
    take_back(&mut written, &mut bytes);
    let shown = self.add(&written);
    let letters = shown.chars().zip(before.shown.chars());
    let same = letters.take_while(|(new, old)| new == old);
    let same: usize = same.map(|(letter, _)| letter.len_utf8()).sum();
    ((before.shown.len() - same) as u64 + bytes, shown[same..].to_owned())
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
        *self = Self::new(hidden);
        steps.push(Step::ToolCall(call));
        steps
      }
      Step::SumsUp(_) => {
        let mut steps = self.rest();
        steps.push(step);
        steps
      }
      // These can come in the middle of a text.
      Step::ToolResult { .. } | Step::Context(_) | Step::Usage(_) | Step::Session(_) | Step::Retry { .. } => vec![step],
    }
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
    self.writers.clear();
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
          for option in &mut choice.options {
            hide(&mut option.label);
            hide(&mut option.description);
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

  /// The last of these is the one that was given, unless nothing of it can be shown yet.
  pub fn entries(&mut self, mut what: What, is_of_agent: bool) -> Vec<What> {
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
          What::Runs {
            called: Some(_), text, ..
          } => *text = hidden.text(take(text)),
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
    let writer = self.writers.entry(helper).or_insert_with(|| Writer::new(&hidden));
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
    let rest = self.writers.get_mut(&helper).map(Writer::rest).unwrap_or_default();
    if is_over {
      self.writers.remove(&helper);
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
