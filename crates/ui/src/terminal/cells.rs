use std::iter;
use std::ops::Range;

use simpleharness_link::terminal::{Ink, Letters, Row};

#[derive(Clone, Copy, Debug)]
pub(super) struct Cell<'r> {
  pub at: u16,
  pub wide: u16,
  pub text: &'r str,
  pub ink: &'r Ink,
}

impl Cell<'_> {
  pub fn end(&self) -> u16 {
    self.at.saturating_add(self.wide)
  }
}

pub(super) fn cells(row: &Row) -> impl Iterator<Item = Cell<'_>> {
  let letters = row.pieces.iter().flat_map(|piece| {
    let (each, one) = match &piece.letters {
      Letters::Each(text) => (Some(text), None),
      Letters::One { text, cells } => (None, Some((&**text, u16::from(*cells)))),
    };
    let each = each.into_iter().flat_map(|text| {
      text
        .char_indices()
        .map(|(at, letter)| (&text[at..at + letter.len_utf8()], 1))
    });
    each.chain(one).map(|(text, wide)| (text, wide, &piece.ink))
  });
  letters.scan(0_u16, |at, (text, wide, ink)| {
    let cell = Cell {
      at: *at,
      wide,
      text,
      ink,
    };
    *at = cell.end();
    Some(cell)
  })
}

pub(super) fn width(row: &Row) -> u16 {
  cells(row).last().map_or(0, |cell| cell.end())
}

pub(super) fn cell_at(row: &Row, column: u16) -> Option<Cell<'_>> {
  cells(row).find(|cell| (cell.at..cell.end()).contains(&column))
}

/// A letter of two cells is in it with both or with none.
pub(super) fn on_whole_letters(row: &Row, range: Range<u16>) -> Range<u16> {
  if range.is_empty() {
    return range;
  }
  let start = cell_at(row, range.start).map_or(range.start, |cell| cell.at);
  let end = cell_at(row, range.end - 1).map_or(range.end, |cell| cell.end());
  start..end
}

pub(super) fn text_in(row: &Row, range: Range<u16>) -> String {
  let inside = cells(row).filter(|cell| range.contains(&cell.at));
  let mut text = String::new();
  for cell in inside {
    match cell.ink.hidden {
      true => text.extend(iter::repeat_n(' ', cell.wide.into())),
      false => text.push_str(cell.text),
    }
  }
  text
}

/// What parts words but never stands in a path or an address, which one wants as a whole.
const PARTS: &str = "\"'`()[]{}<>|,;│";

#[derive(Clone, Copy, PartialEq)]
enum Kind {
  Word,
  Blank,
  Sign,
}

fn kind(text: &str) -> Kind {
  match text.chars().next() {
    None => Kind::Blank,
    Some(letter) if letter.is_whitespace() => Kind::Blank,
    Some(letter) if PARTS.contains(letter) => Kind::Sign,
    Some(_) => Kind::Word,
  }
}

/// The cells around this one that are of its word, or else the blanks or signs around it. What lies behind the letters of the
/// row is blank as well.
pub(super) fn word_around(row: &Row, column: u16, columns: u16) -> Range<u16> {
  let end = width(row);
  let here = cell_at(row, column).map_or(Kind::Blank, |cell| kind(cell.text));
  let mut word = match cell_at(row, column) {
    Some(cell) => cell.at..cell.end(),
    None => end.min(column)..columns,
  };
  let all: Vec<_> = cells(row).collect();
  for cell in all.iter().rev() {
    if cell.end() == word.start && kind(cell.text) == here {
      word.start = cell.at;
    }
  }
  for cell in &all {
    if cell.at == word.end && kind(cell.text) == here {
      word.end = cell.end();
    }
  }
  if here == Kind::Blank && word.end == end {
    word.end = columns.max(end);
  }
  word
}

pub(super) fn are_of_one_word(one: &str, next: &str) -> bool {
  kind(one) == Kind::Word && kind(next) == Kind::Word
}
