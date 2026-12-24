use std::borrow::Cow;
use std::ops::Range;

use pulldown_cmark::{Event, Tag, TagEnd};

use super::written::{Edits, is_block, is_escaped, line_of, read};

/// Each reads what the one before has made of the text: a list can stand in what was one paragraph until then.
const READINGS: usize = 12;
/// With more room before it a line is code, or goes on with the text above it.
const MOST_ROOM: usize = 3;
const BELONGS_FROM: usize = 2;
/// A longer one is a year, unless it counts on.
const LONGEST_NUMBER: usize = 3;

pub(crate) struct Meant<'a> {
  pub text: Cow<'a, str>,
  begins_in_source: Vec<usize>,
}

pub(crate) fn meant(source: &str, grows: bool) -> Meant<'_> {
  let mut text = Cow::Borrowed(source);
  let mut begins_in_source: Vec<_> = begins_of_lines(source).collect();
  for left in (0..READINGS).rev() {
    let Reading {
      parted_from_above: parted,
      mut changes,
      mut last_changes,
      ..
    } = Reading::of(&text, grows);
    if changes.is_empty() || left == 0 {
      if !last_changes.is_empty() {
        text = Cow::Owned(last_changes.made(&text));
      }
      break;
    }
    if !parted.is_empty() {
      begins_in_source = with_parted(&text, &begins_in_source, &parted);
    }
    text = Cow::Owned(changes.made(&text));
  }
  Meant { text, begins_in_source }
}

impl Meant<'_> {
  /// An empty line that was put there has the same place in the source as the next.
  pub fn begins_here_and_in_source(&self) -> Vec<(usize, usize)> {
    begins_of_lines(&self.text)
      .zip(self.begins_in_source.iter().copied())
      .collect()
  }
}

fn begins_of_lines(text: &str) -> impl Iterator<Item = usize> {
  [0].into_iter().chain(text.match_indices('\n').map(|(at, _)| at + 1))
}

fn with_parted(text: &str, begins_in_source: &[usize], parted: &[usize]) -> Vec<usize> {
  let mut parted = parted.iter().peekable();
  let mut lines = Vec::with_capacity(begins_in_source.len() + parted.len());
  for (begins, in_source) in begins_of_lines(text).zip(begins_in_source) {
    if parted.next_if_eq(&&begins).is_some() {
      lines.push(*in_source);
    }
    lines.push(*in_source);
  }
  lines
}

/// In columns behind the marks of the quotes around it.
#[derive(Clone, Copy)]
struct Item {
  mark: usize,
  words: usize,
}

impl Item {
  fn owns(&self, column: usize) -> bool {
    column >= self.mark + BELONGS_FROM
  }
}

enum Around {
  Quote,
  Note,
  List { next: Option<u64> },
  Item(Item),
  Paragraph,
  Code,
  Other,
}

#[derive(Default)]
struct Reading<'a> {
  source: &'a str,
  grows: bool,
  around: Vec<Around>,
  links: usize,
  marks: usize,
  line_break: Option<Range<usize>>,
  /// How far the rest of a paragraph moves with the line in it that begins something else.
  moves: Option<isize>,
  is_parted: bool,
  parted_from_above: Vec<usize>,
  changes: Edits,
  /// These change nothing that would have to be read again.
  last_changes: Edits,
  before_open_code: Option<[usize; 3]>,
}

impl<'a> Reading<'a> {
  fn of(source: &'a str, grows: bool) -> Self {
    let mut reading = Self {
      source,
      grows,
      ..Self::default()
    };
    for (event, range) in read(source) {
      reading.hear(&event, range);
    }
    reading
  }

  fn hear(&mut self, event: &Event<'_>, range: Range<usize>) {
    match event {
      Event::Start(tag) if is_block(tag) => {
        self.end_words(range.start);
        let around = match tag {
          Tag::BlockQuote(_) => Around::Quote,
          Tag::FootnoteDefinition(_) => Around::Note,
          Tag::List(_) => Around::List { next: None },
          Tag::Item => Around::Item(self.item(range)),
          Tag::Paragraph => {
            self.paragraph(range.start);
            Around::Paragraph
          }
          Tag::CodeBlock(_) | Tag::HtmlBlock => Around::Code,
          _ => Around::Other,
        };
        self.around.push(around);
      }
      Event::End(TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough) => self.marks -= 1,
      Event::End(TagEnd::Link | TagEnd::Image) => self.links -= 1,
      Event::End(_) => {
        self.end_words(range.end);
        self.around.pop();
      }
      Event::SoftBreak | Event::HardBreak => {
        if matches!(event, Event::SoftBreak) {
          self.last_changes.put(range.start..range.start, "  ");
        }
        self.line_break = Some(range);
      }
      Event::Rule => self.end_words(range.start),
      _ => self.words(event, range),
    }
  }

  fn words(&mut self, event: &Event<'_>, range: Range<usize>) {
    if let Some(line_break) = self.line_break.take() {
      self.line(range.start, line_break);
    }
    match event {
      Event::Start(Tag::Link { .. } | Tag::Image { .. }) => self.links += 1,
      Event::Start(_) => self.marks += 1,
      Event::Text(_) if !matches!(self.around.last(), Some(Around::Code)) => self.text(&range),
      _ => {}
    }
  }

  fn end_words(&mut self, end: usize) {
    if let Some([parted, changes, last_changes]) = self.before_open_code.take()
      && self.can_go_on(end)
    {
      self.parted_from_above.truncate(parted);
      self.changes.truncate(changes);
      self.last_changes.truncate(last_changes);
    }
    self.line_break = None;
    self.moves = None;
    self.is_parted = false;
  }

  fn can_go_on(&self, end: usize) -> bool {
    self.grows && self.source[end..].trim().is_empty()
  }

  fn is_in_note(&self) -> bool {
    self.around.iter().any(|around| matches!(around, Around::Note))
  }

  fn item(&mut self, range: Range<usize>) -> Item {
    let source = self.source;
    let is_mark = |byte: &u8| byte.is_ascii_digit() || b"-+*".contains(byte);
    // With a tab before it pulldown-cmark says a place that is too early, up to the end of the line above.
    let before_mark = source.as_bytes()[range.start..]
      .iter()
      .take_while(|byte| !is_mark(byte));
    let at = range.start + before_mark.count();
    let line = line_of(source, at);
    let room_at = line + behind_quotes(&source[line..at]);
    let digits = count(&source[at..], |char| char.is_ascii_digit());
    let mark_end = at + digits.max(1) + usize::from(digits > 0);
    let words_at = mark_end + count(&source[mark_end..], is_room);
    let mark = self.columns(line, room_at..at);
    let room = match self.columns(line, mark_end..words_at) {
      1..=4 if !source[words_at..].starts_with('\n') && words_at < source.len() => {
        self.columns(line, mark_end..words_at)
      }
      _ => 1,
    };
    let item = Item {
      mark,
      words: mark + (mark_end - at) + room,
    };
    if self.is_in_note() {
      return item;
    }
    let number = source[at..at + digits].parse().ok();
    let Some(Around::List { next }) = self.around.last_mut() else {
      return item;
    };
    let counts_on = next.is_some() && *next == number;
    *next = next.or(number).map(|number: u64| number + 1);
    if digits > LONGEST_NUMBER && !counts_on {
      self.changes.put(at + digits..at + digits, "\\");
    }
    item
  }

  /// One right behind the title of a note, such as `[!TIP]`, begins no list either.
  fn paragraph(&mut self, at: usize) {
    let line = line_of(self.source, at);
    let before = &self.source[line..at];
    let begins_line = before.chars().all(|char| char == '>' || is_room(char));
    if line > 0 && begins_line && is_number(&self.source[at..]) && !self.is_in_note() {
      self.part(line, line - 1..line, before);
    }
  }

  fn line(&mut self, words: usize, line_break: Range<usize>) {
    let is_text = matches!(self.around.last(), Some(Around::Paragraph | Around::Item(_)));
    let is_done = self.is_parted && self.moves.is_none();
    if !is_text || is_done || self.links + self.marks > 0 || self.is_in_note() {
      return;
    }
    let source = self.source;
    let line = line_of(source, words);
    let room_at = line + behind_quotes(&source[line..words]);
    let room = room_at..room_at + count(&source[room_at..], is_room);
    let column = self.columns(line, room.clone());
    if let Some(by) = self.moves {
      let column = column.saturating_add_signed(by);
      self.changes.put(room, " ".repeat(column));
      return;
    }
    if !is_number(&source[room.end..]) {
      return;
    }
    let around = self.around.iter().rev();
    let around = around.take_while(|around| !matches!(around, Around::Quote));
    let mut items = around.filter_map(|around| match around {
      Around::Item(item) => Some(item),
      _ => None,
    });
    let owner = items.find(|item| item.owns(column));
    let least = owner.map_or(0, |item| item.words);
    self.part(line, line_break, &source[line..room_at]);
    self.is_parted = true;
    if !(least..=least + MOST_ROOM).contains(&column) {
      self.moves = Some(least as isize - column as isize);
      self.changes.put(room, " ".repeat(least));
    }
  }

  /// The end of the line above goes as well, for before an empty one a backslash is no line break but a letter.
  fn part(&mut self, line: usize, line_break: Range<usize>, before: &str) {
    let quotes = before.replace(|char| char != '>', " ");
    self.changes.put(line_break, format!("\n{}\n", quotes.trim_end()));
    self.parted_from_above.push(line);
  }

  fn columns(&self, line: usize, range: Range<usize>) -> usize {
    let until = |at: usize| {
      self.source[line..at].chars().fold(0, |column, char| match char {
        '\t' => column + 4 - column % 4,
        _ => column + 1,
      })
    };
    until(range.end) - until(range.start)
  }

  fn text(&mut self, range: &Range<usize>) {
    let is_code = self.source[range.clone()].bytes().all(|byte| byte == b'`');
    if is_code && !is_escaped(self.source, range.start) {
      let made = [
        self.parted_from_above.len(),
        self.changes.len(),
        self.last_changes.len(),
      ];
      self.before_open_code.get_or_insert(made);
    }
  }
}

fn is_room(char: char) -> bool {
  matches!(char, ' ' | '\t')
}

fn count(text: &str, is_one: impl Fn(char) -> bool) -> usize {
  text.len() - text.trim_start_matches(is_one).len()
}

/// Before a mark of a list there is no other `>` than those of quotes.
fn behind_quotes(before: &str) -> usize {
  let Some(at) = before.rfind('>') else {
    return 0;
  };
  at + 1 + usize::from(before[at + 1..].starts_with(' '))
}

fn is_number(words: &str) -> bool {
  let digits = count(words, |char| char.is_ascii_digit());
  (1..=LONGEST_NUMBER).contains(&digits)
    && words[digits..]
      .strip_prefix(['.', ')'])
      .is_some_and(|after| after.starts_with(is_room))
}
