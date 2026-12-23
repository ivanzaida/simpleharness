use std::borrow::Cow;
use std::ops::Range;

use pulldown_cmark::Event;

use super::unfinished::settled;
use super::written::{Defined, Written, line_of, read, written};

/// Not smaller, for each piece is laid out by itself, and not larger, for the last one is built again with all that comes.
const LEAST: usize = 2048;

/// A reply cut between two blocks of it. While it grows only what stands after the last cut is read again.
pub struct Pieces<S> {
  text: String,
  is_whole: bool,
  cut: Vec<Piece<S>>,
  last: Option<Piece<S>>,
}

struct Piece<S> {
  source: Range<usize>,
  defined: Defined,
  codes_before: usize,
  written: Written,
  shown: Option<S>,
}

impl<S> Default for Pieces<S> {
  fn default() -> Self {
    Self {
      text: String::new(),
      is_whole: false,
      cut: Vec::new(),
      last: None,
    }
  }
}

impl<S> Pieces<S> {
  pub fn iter(&self) -> impl Iterator<Item = (usize, &S)> {
    let pieces = self.cut.iter().chain(&self.last).enumerate();
    pieces.filter_map(|(number, piece)| Some((number, piece.shown.as_ref()?)))
  }

  pub fn follow(&mut self, text: &str, grows: bool, show: impl Fn(&Written) -> S) {
    let text = with_plain_ends(text);
    if self.last.is_some() && self.is_whole != grows && *text == self.text {
      return;
    }
    if !text.starts_with(&self.text) {
      self.cut.clear();
    }
    let mut from = self.cut.last().map_or(0, |piece| piece.source.end);
    let mut defined = self.defined();
    let mut codes = self
      .cut
      .last()
      .map_or(0, |piece| piece.codes_before + piece.written.codes.len());
    let mut add = |source: Range<usize>, shown: &str| {
      let own = Defined::of(shown);
      defined.add(&own);
      let written = written(shown, &defined, codes);
      let piece = Piece {
        source,
        defined: own,
        codes_before: codes,
        shown: shows(&written).then(|| show(&written)),
        written,
      };
      codes += piece.written.codes.len();
      piece
    };
    // What a line is, only its end tells.
    let sure = if grows { line_of(&text, text.len()) } else { text.len() };
    let begun = from;
    for at in blocks(&text[begun..]).into_iter().map(|at| begun + at) {
      if at - from >= LEAST && at < sure {
        self.cut.push(add(from..at, &text[from..at]));
        from = at;
      }
    }
    let rest = &text[from..];
    let rest = if grows { settled(rest) } else { Cow::Borrowed(rest) };
    self.last = Some(add(from..text.len(), &rest));
    self.text = text.into_owned();
    self.is_whole = !grows;
    self.name_what_was_lacking(&show);
  }

  fn defined(&self) -> Defined {
    let mut defined = Defined::default();
    for piece in &self.cut {
      defined.add(&piece.defined);
    }
    defined
  }

  /// The address of a name can stand further below than the link.
  fn name_what_was_lacking(&mut self, show: impl Fn(&Written) -> S) {
    let mut defined = self.defined();
    if let Some(last) = &self.last {
      defined.add(&last.defined);
    }
    for piece in &mut self.cut {
      if piece.written.names_without_address.iter().any(|name| defined.has(name)) {
        let source = &self.text[piece.source.clone()];
        piece.written = written(source, &defined, piece.codes_before);
        piece.shown = shows(&piece.written).then(|| show(&piece.written));
      }
    }
  }
}

fn with_plain_ends(text: &str) -> Cow<'_, str> {
  match text.contains('\r') {
    true => Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n")),
    false => Cow::Borrowed(text),
  }
}

/// A text of nothing but addresses for names shows nothing.
fn shows(written: &Written) -> bool {
  read(&written.source).next().is_some()
}

/// The lines at which the blocks begin that stand in no other.
fn blocks(text: &str) -> Vec<usize> {
  let mut blocks = Vec::new();
  let mut deep = 0;
  for (event, range) in read(text) {
    if deep == 0 && !matches!(event, Event::End(_)) {
      blocks.push(line_of(text, range.start));
    }
    match event {
      Event::Start(_) => deep += 1,
      Event::End(_) => deep -= 1,
      _ => {}
    }
  }
  blocks
}
