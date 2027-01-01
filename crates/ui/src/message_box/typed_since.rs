use std::iter;
use std::ops::Range;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lurq::app::events::{EditCommand, TextInputEvent};
use lurq::components::{InputEditError, InputSelection, TextInputController};
use lurq::core::Signal;

use super::slash::How;
use crate::signals::set;

/// As many as lurq keeps.
const MOST_STEPS: usize = 128;

#[derive(Clone, Default)]
pub struct TypedSince(Arc<Mutex<Own>>);

#[derive(Default)]
struct Own {
  field: Option<TextInputController>,
  writes_itself: bool,
  sent: Option<Sent>,
}

struct Sent {
  box_text: Signal<String>,
  text: String,
  now: Written,
  /// The same text can have stood there as what was sent and as what was typed.
  undo: Vec<Written>,
  redo: Vec<Written>,
  caret: Option<usize>,
}

#[derive(Clone, Default)]
struct Written {
  text: String,
  new: Vec<Range<usize>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotSent {
  pub text: String,
  pub anchor: usize,
  pub caret: usize,
  steps: Option<Vec<String>>,
}

impl TypedSince {
  pub fn begins(&self, box_text: &Signal<String>) {
    let text = box_text.get_untracked();
    self.own().sent = Some(Sent {
      box_text: box_text.clone(),
      now: Written {
        text: text.clone(),
        new: Vec::new(),
      },
      undo: Vec::new(),
      redo: Vec::new(),
      text,
      caret: None,
    });
  }

  pub fn sent(&self) -> Option<String> {
    self.own().sent.as_ref().map(|sent| sent.text.clone())
  }

  pub fn is_new(&self, bytes: &Range<usize>) -> bool {
    let own = self.own();
    let holds = |new: &Range<usize>| new.start <= bytes.start && bytes.end <= new.end;
    own.sent.as_ref().is_some_and(|sent| sent.now.new.iter().any(holds))
  }

  /// Its word takes the place of what was selected when it began, by the bytes of the text that stood there then.
  pub fn is_composing(&self) -> bool {
    let field = self.own().field.clone();
    field.is_some_and(|field| field.selection() == Err(InputEditError::Composing))
  }

  /// It changes nothing in the box.
  pub fn ends(&self) -> NotSent {
    let (sent, field) = {
      let mut own = self.own();
      (own.sent.take(), own.field.clone())
    };
    let Some(mut sent) = sent else {
      return NotSent::default();
    };
    let text = sent.box_text.get_untracked();
    sent.now.catches_up(&text);
    let selection = field.and_then(|field| field.selection().ok());
    let caret = selection.map(|selection| selection.caret).or(sent.caret);
    let caret = caret.unwrap_or(text.len());
    let anchor = selection.and_then(|selection| selection.anchor).unwrap_or(caret);
    NotSent {
      text: sent.now.not_sent(),
      steps: sent.steps(),
      anchor: sent.now.new_before(anchor),
      caret: sent.now.new_before(caret),
    }
  }

  /// Ctrl+Z goes through what was typed since, and does not bring back the message.
  pub fn puts(&self, box_text: &Signal<String>, rest: &NotSent) {
    let field = self.own().field.clone();
    if let (Some(field), Some(steps)) = (&field, &rest.steps) {
      self.own().writes_itself = true;
      // While the window closes there can be no field any more.
      _ = begins_anew(field, box_text, steps);
      self.own().writes_itself = false;
    }
    set(box_text, rest.text.clone());
    if !rest.text.is_empty() {
      _ = field.map(|field| field.select(rest.anchor, rest.caret));
    }
  }

  pub(super) fn writes_itself(&self) -> bool {
    self.own().writes_itself
  }

  /// A new chat that begins gets another box while its message is on its way.
  pub(super) fn is_in(&self, field: &TextInputController) -> Option<usize> {
    let mut own = self.own();
    own.field = Some(field.clone());
    own.sent.as_ref().and_then(|sent| sent.caret)
  }

  pub(super) fn hears_caret(&self, selection: &InputSelection) {
    if let Some(sent) = &mut self.own().sent {
      sent.caret = Some(selection.caret);
    }
  }

  /// lurq tells of an edit before it is made.
  pub(super) fn hears_edit(&self, event: &TextInputEvent, how: &How) {
    let mut own = self.own();
    let Some(sent) = own.sent.as_mut().filter(|sent| sent.box_text.id() == event.value.id()) else {
      return;
    };
    sent.now.catches_up(&event.value.get_untracked());
    let text = &event.new_value;
    match how {
      How::BringsBack => sent.brings_back(text, event.keyboard.edit_command() == Some(EditCommand::Redo)),
      How::Writes {
        in_place_of,
        goes_on_typing,
      } => {
        if !goes_on_typing {
          keeps(&mut sent.undo, sent.now.clone());
        }
        sent.redo.clear();
        sent.now.is_edited(text, in_place_of);
      }
    }
  }

  fn own(&self) -> MutexGuard<'_, Own> {
    self.0.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

impl Sent {
  /// `None` if nobody has written since.
  fn steps(&self) -> Option<Vec<String>> {
    let is_as_sent = self.undo.is_empty() && self.redo.is_empty() && self.now.new.is_empty();
    (!is_as_sent).then(|| self.undo.iter().chain([&self.now]).map(Written::not_sent).collect())
  }

  fn brings_back(&mut self, text: &str, is_redo: bool) {
    let (from, to) = match is_redo {
      true => (&mut self.redo, &mut self.undo),
      false => (&mut self.undo, &mut self.redo),
    };
    keeps(to, self.now.clone());
    match from.iter().rposition(|step| step.text == text) {
      Some(at) => {
        self.now = from.swap_remove(at);
        from.truncate(at);
      }
      // From before it was sent.
      None => self.now.catches_up(text),
    }
  }
}

/// lurq forgets its steps only as others take their place: an undone one goes with the next edit.
fn begins_anew(field: &TextInputController, box_text: &Signal<String>, steps: &[String]) -> Result<(), InputEditError> {
  while field.undo()? {}
  box_text.set(String::new());
  let mut now = "";
  for step in steps {
    if step == now {
      continue;
    }
    let (before, behind) = ends(now, step);
    field.select(before, now.len() - behind)?;
    field.replace_selection(&step[before..step.len() - behind])?;
    now = step;
  }
  if steps.iter().all(String::is_empty) {
    field.replace_selection(" ")?;
  }
  Ok(())
}

fn keeps(steps: &mut Vec<Written>, step: Written) {
  steps.push(step);
  if steps.len() > MOST_STEPS {
    steps.remove(0);
  }
}

impl Written {
  fn not_sent(&self) -> String {
    self.new.iter().map(|new| &self.text[new.clone()]).collect()
  }

  /// Nothing says where, so it is where the two differ.
  fn catches_up(&mut self, text: &str) {
    let (before, behind) = ends(&self.text, text);
    self.becomes(text, before, behind);
  }

  fn is_edited(&mut self, text: &str, in_place_of: &Range<usize>) {
    let behind = self.text.get(in_place_of.end..);
    let has_both_ends = self
      .text
      .get(..in_place_of.start)
      .is_some_and(|before| text.starts_with(before))
      && behind.is_some_and(|behind| text[in_place_of.start..].ends_with(behind));
    match has_both_ends {
      true => self.becomes(text, in_place_of.start, self.text.len() - in_place_of.end),
      false => self.catches_up(text),
    }
  }

  fn becomes(&mut self, text: &str, before: usize, behind: usize) {
    self.replaces(before..self.text.len() - behind, text.len() - behind - before);
    text.clone_into(&mut self.text);
  }

  fn replaces(&mut self, gone: Range<usize>, comes: usize) {
    let moved = |at: usize| at - gone.end + gone.start + comes;
    let before = self.new.iter().map(|new| new.start..new.end.min(gone.start));
    let behind = self
      .new
      .iter()
      .filter(|new| new.end > gone.end)
      .map(|new| moved(new.start.max(gone.end))..moved(new.end));
    let now = before.chain(iter::once(gone.start..gone.start + comes)).chain(behind);
    let mut all: Vec<Range<usize>> = Vec::new();
    for new in now.filter(|new| new.start < new.end) {
      match all.last_mut().filter(|last| last.end == new.start) {
        Some(last) => last.end = new.end,
        None => all.push(new),
      }
    }
    self.new = all;
  }

  fn new_before(&self, at: usize) -> usize {
    let before = self.new.iter().map(|new| new.end.min(at).saturating_sub(new.start));
    before.sum()
  }
}

fn ends(one: &str, other: &str) -> (usize, usize) {
  let before = same(one.chars(), other.chars());
  let behind = same(one[before..].chars().rev(), other[before..].chars().rev());
  (before, behind)
}

fn same(one: impl Iterator<Item = char>, other: impl Iterator<Item = char>) -> usize {
  let same = one.zip(other).take_while(|(one, other)| one == other);
  same.map(|(same, _)| same.len_utf8()).sum()
}

#[cfg(test)]
mod tests {
  use std::ops::Range;

  use super::{MOST_STEPS, Written, keeps};

  type Edit = (Range<usize>, &'static str);

  #[test]
  fn typed_since_keeps_what_was_typed_wherever_that_was() {
    let cases: [(&str, &[Edit], &str, usize); 10] = [
      ("abc", &[(3..3, "abcd"), (4..4, "abcde")], "de", 1),
      ("abc", &[(0..0, "xabc"), (1..1, "xyabc")], "xy", 1),
      ("abc", &[(1..1, "axbc"), (4..4, "axbcy")], "xy", 2),
      ("abc", &[(0..0, "aabc")], "a", 1),
      ("the cat", &[(0..7, "the")], "the", 1),
      ("abc", &[(3..3, "abcd"), (3..4, "abc")], "", 0),
      ("abc", &[(3..3, "abcde"), (1..4, "ae")], "e", 1),
      ("abc", &[(3..3, "abcde"), (4..4, "abcdxe")], "dxe", 1),
      ("aé", &[(1..1, "aéé")], "é", 1),
      // Not what it says it is, so the two texts are compared.
      ("abc", &[(9..9, "abcd")], "d", 1),
    ];
    for (sent, edits, rest, ranges) in cases {
      let mut written = Written {
        text: sent.to_owned(),
        new: Vec::new(),
      };
      for (in_place_of, text) in edits {
        written.is_edited(text, in_place_of);
      }
      let left: String = written.new.iter().map(|new| &written.text[new.clone()]).collect();
      assert_eq!((&*left, written.new.len()), (rest, ranges), "{sent} {edits:?}");
    }
  }

  #[test]
  fn typed_since_keeps_no_more_steps_than_can_be_undone() {
    let mut steps = Vec::new();
    (0..MOST_STEPS + 9).for_each(|_| keeps(&mut steps, Written::default()));
    assert_eq!(steps.len(), MOST_STEPS);
  }
}
