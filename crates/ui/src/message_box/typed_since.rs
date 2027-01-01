use std::collections::HashMap;
use std::iter;
use std::ops::Range;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lurq::app::events::{EditCommand, TextInputEvent};
use lurq::components::{InputSelection, TextInputController};
use lurq::core::Signal;

use super::naming::caret_after;

/// The box takes it from whoever is around, as it does with `Drops`, and whoever sends the message begins and ends it.
#[derive(Clone, Default)]
pub struct TypedSince(Arc<Mutex<Own>>);

#[derive(Default)]
struct Own {
  field: Option<TextInputController>,
  sent: Option<Sent>,
}

struct Sent {
  box_text: Signal<String>,
  text: String,
  now: Written,
  /// Ctrl+Z brings back a text only.
  stood_there: HashMap<String, Vec<Range<usize>>>,
  caret: Option<usize>,
}

struct Written {
  text: String,
  new: Vec<Range<usize>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotSent {
  pub text: String,
  pub anchor: usize,
  pub caret: usize,
}

impl TypedSince {
  pub fn begins(&self, box_text: &Signal<String>) {
    let text = box_text.get_untracked();
    let now = Written {
      text: text.clone(),
      new: Vec::new(),
    };
    self.own().sent = Some(Sent {
      box_text: box_text.clone(),
      stood_there: HashMap::from([(text.clone(), Vec::new())]),
      text,
      now,
      caret: None,
    });
  }

  pub fn sent(&self) -> Option<String> {
    self.own().sent.as_ref().map(|sent| sent.text.clone())
  }

  /// What is left of the box without the message. It changes nothing in the box.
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
      text: sent.now.new.iter().map(|new| &text[new.clone()]).collect(),
      anchor: sent.now.new_before(anchor),
      caret: sent.now.new_before(caret),
    }
  }

  /// Once the text of the rest is in the box.
  pub fn selects(&self, rest: &NotSent) {
    let field = self.own().field.clone();
    // While an input method writes, its word stays where it is.
    _ = field.map(|field| field.select(rest.anchor, rest.caret));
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
  pub(super) fn hears_edit(&self, event: &TextInputEvent, field: &TextInputController) {
    let selected = field.selection().ok().map(|selection| selection.range());
    let brings_back = matches!(
      event.keyboard.edit_command(),
      Some(EditCommand::Undo | EditCommand::Redo)
    );
    let mut own = self.own();
    let Some(sent) = own.sent.as_mut().filter(|sent| sent.box_text.id() == event.value.id()) else {
      return;
    };
    sent.now.catches_up(&event.value.get_untracked());
    let text = &event.new_value;
    match selected.filter(|_| !brings_back) {
      Some(selected) => sent.now.is_edited(text, selected.start, caret_after(event, &selected)),
      None => sent.now.catches_up(text),
    }
    if let Some(new) = sent.stood_there.get(text).filter(|_| brings_back) {
      sent.now.new.clone_from(new);
    }
    sent.stood_there.insert(text.clone(), sent.now.new.clone());
  }

  fn own(&self) -> MutexGuard<'_, Own> {
    self.0.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

impl Written {
  /// Nothing says where, so it is where the two differ.
  fn catches_up(&mut self, text: &str) {
    let before = same(self.text.chars(), text.chars());
    let behind = same(self.text[before..].chars().rev(), text[before..].chars().rev());
    self.becomes(text, before, behind);
  }

  /// Of letters that are the same only the caret tells which ones are new.
  fn is_edited(&mut self, text: &str, selected_from: usize, caret: usize) {
    let behind = text.get(caret..).filter(|behind| self.text.ends_with(behind));
    let Some(behind) = behind.map(str::len) else {
      return self.catches_up(text);
    };
    let (was, is) = (&self.text[..self.text.len() - behind], &text[..caret]);
    let before = same(was.chars(), is.chars()).min(selected_from);
    self.becomes(text, before, behind);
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
    self.new = now.filter(|new| new.start < new.end).collect();
  }

  fn new_before(&self, at: usize) -> usize {
    let before = self.new.iter().map(|new| new.end.min(at).saturating_sub(new.start));
    before.sum()
  }
}

fn same(one: impl Iterator<Item = char>, other: impl Iterator<Item = char>) -> usize {
  let same = one.zip(other).take_while(|(one, other)| one == other);
  same.map(|(same, _)| same.len_utf8()).sum()
}

#[cfg(test)]
mod tests {
  use super::Written;

  /// Where the selection began, the text after the edit and the caret in that.
  type Edit = (usize, &'static str, usize);

  #[test]
  fn typed_since_keeps_what_was_typed_wherever_that_was() {
    let cases: [(&str, &[Edit], &str, usize); 9] = [
      ("abc", &[(3, "abcd", 4), (4, "abcde", 5)], "de", 2),
      ("abc", &[(0, "xabc", 1), (1, "xyabc", 2)], "xy", 2),
      ("abc", &[(1, "axbc", 2), (4, "axbcy", 5)], "xy", 2),
      ("abc", &[(0, "aabc", 1)], "a", 1),
      ("the cat", &[(0, "the", 3)], "the", 3),
      ("abc", &[(3, "abcd", 4), (4, "abc", 3)], "", 0),
      ("abc", &[(3, "abcde", 5), (1, "ae", 1)], "e", 0),
      ("aé", &[(1, "aéé", 3)], "é", 2),
      ("", &[(0, "x", 1)], "x", 1),
    ];
    for (sent, edits, rest, caret) in cases {
      let mut written = Written {
        text: sent.to_owned(),
        new: Vec::new(),
      };
      for (from, text, caret) in edits {
        written.is_edited(text, *from, *caret);
      }
      let left: String = written.new.iter().map(|new| &written.text[new.clone()]).collect();
      let at = edits.last().map_or(0, |(_, _, caret)| written.new_before(*caret));
      assert_eq!((&*left, at), (rest, caret), "{sent} {edits:?}");
    }
  }
}
