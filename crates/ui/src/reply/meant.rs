use std::borrow::Cow;
use std::mem;
use std::ops::Range;

use pulldown_cmark::{Event, HeadingLevel, Tag, TagEnd};

use super::leads::Address;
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
      mut changes_after_the_last_reading,
      ..
    } = Reading::of(&text, grows);
    if changes.is_empty() || left == 0 {
      if !changes_after_the_last_reading.is_empty() {
        text = Cow::Owned(changes_after_the_last_reading.made(&text));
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
  is_numbered: bool,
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
  List {
    numbered: Option<Item>,
    next: Option<u64>,
    begins_with_year: bool,
  },
  Item(Item),
  Paragraph,
  Code,
  Other,
}

struct LinesToMove {
  range: Range<usize>,
  columns: isize,
}

#[derive(Default)]
struct Reading<'a> {
  source: &'a str,
  grows: bool,
  around: Vec<Around>,
  numbered_right_before: Option<Item>,
  links: usize,
  marks: usize,
  line_break: Option<Range<usize>>,
  lines_to_move: Option<LinesToMove>,
  is_parted: bool,
  stars: Vec<(Range<usize>, usize)>,
  parted_from_above: Vec<usize>,
  changes: Edits,
  changes_after_the_last_reading: Edits,
  before_open_code: Option<[usize; 4]>,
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
    let numbered = self.numbered_right_before.take();
    match event {
      Event::Start(tag) if is_block(tag) => {
        self.end_words(range.start);
        let around = match tag {
          Tag::BlockQuote(_) => Around::Quote,
          Tag::FootnoteDefinition(_) => Around::Note,
          Tag::List(_) => Around::List {
            numbered,
            next: None,
            begins_with_year: false,
          },
          Tag::Item => Around::Item(self.item(range)),
          Tag::Paragraph => {
            self.paragraph(range.start);
            Around::Paragraph
          }
          // One of several lines is a text with a line of `=` or `-` below it, which can still become a point.
          Tag::Heading { level, .. } => {
            self.paragraph(range.start);
            if *level == HeadingLevel::H2 {
              self.dashes_below(range);
            }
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
        if let Some(Around::List { numbered, .. }) = self.around.pop() {
          self.numbered_right_before = numbered;
        }
      }
      Event::SoftBreak | Event::HardBreak => {
        if matches!(event, Event::SoftBreak) {
          self.changes_after_the_last_reading.put(range.start..range.start, "  ");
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
    if let Some(lines) = &mut self.lines_to_move {
      lines.range.end = lines.range.end.max(range.end);
    }
    match event {
      Event::Start(Tag::Link { .. } | Tag::Image { .. }) => self.links += 1,
      Event::Start(tag) => {
        self.marks += 1;
        match tag {
          Tag::Strong => self.keep_as_written(range, 2),
          Tag::Emphasis => self.keep_as_written(range, 1),
          _ => {}
        }
      }
      Event::Text(_) if !matches!(self.around.last(), Some(Around::Code)) => self.text(range),
      _ => {}
    }
  }

  fn end_words(&mut self, end: usize) {
    self.close_bold(end);
    if let Some([code, parted, changes, changes_after_the_last_reading]) = self.before_open_code.take()
      && self.can_go_on(end)
    {
      self.lines_to_move.take_if(|lines| lines.range.start > code);
      self.parted_from_above.truncate(parted);
      self.changes.truncate(changes);
      self
        .changes_after_the_last_reading
        .truncate(changes_after_the_last_reading);
    }
    if let Some(LinesToMove { range, columns }) = self.lines_to_move.take() {
      for (line, room) in self.rooms(range) {
        let column = self.columns(line, room.clone()).saturating_add_signed(columns);
        self.changes.put(room, " ".repeat(column));
      }
    }
    self.line_break = None;
    self.is_parted = false;
  }

  fn can_go_on(&self, end: usize) -> bool {
    self.grows && self.source[end..].trim().is_empty()
  }

  fn is_in_note(&self) -> bool {
    self.around.iter().any(|around| matches!(around, Around::Note))
  }

  fn quotes(&self) -> usize {
    let quotes = self.around.iter().filter(|around| matches!(around, Around::Quote));
    quotes.count()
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
      is_numbered: digits > 0,
      mark,
      words: mark + (mark_end - at) + room,
    };
    if self.is_in_note() {
      return item;
    }
    let number = source[at..at + digits].parse().ok();
    let Some(Around::List {
      numbered,
      next,
      begins_with_year,
    }) = self.around.last_mut()
    else {
      return item;
    };
    let is_long = digits > LONGEST_NUMBER;
    *begins_with_year |= next.is_none() && is_long;
    let counts_on = !*begins_with_year && *next == number;
    *next = next.or(number).map(|number: u64| number + 1);
    if is_long && !counts_on {
      self.changes.put(at + digits..at + digits, "\\");
      return item;
    }
    match *numbered {
      Some(above) if above.owns(item.mark) && above.words > item.mark => {
        self.move_in(line..range.end, item.mark, above.words - item.mark);
      }
      _ => *numbered = item.is_numbered.then_some(item),
    }
    item
  }

  /// Until behind the column of its mark an item has nothing but room in all of its lines. What follows can be code.
  fn move_in(&mut self, lines: Range<usize>, mark: usize, by: usize) {
    for (line, all) in self.rooms(lines) {
      let mut room = all.start..all.start;
      while self.columns(line, room.clone()) < mark && room.end < all.end {
        room.end += 1;
      }
      // Behind other columns a tab would be another number of them.
      if self.source[room.clone()].contains('\t') {
        let columns = self.columns(line, room.clone()) + by;
        self.changes.put(room, " ".repeat(columns));
      } else {
        self.changes.put(room.start..room.start, " ".repeat(by));
      }
    }
  }

  fn rooms(&self, lines: Range<usize>) -> Vec<(usize, Range<usize>)> {
    let source = self.source;
    let quotes = self.quotes();
    let mut rooms = Vec::new();
    let mut line = lines.start;
    while line < lines.end {
      let end = source[line..].find('\n').map_or(source.len(), |at| line + at + 1);
      if let Some(at) = behind_so_many_quotes(&source[line..end], quotes).map(|at| line + at) {
        let room = at..at + count(&source[at..end], is_room);
        if !source[room.end..end].trim().is_empty() {
          rooms.push((line, room));
        }
      }
      line = end;
    }
    rooms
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

  fn dashes_below(&mut self, range: Range<usize>) {
    let block = self.source[range.clone()].trim_end();
    let Some(line) = block.rfind('\n').map(|at| at + 1) else {
      return;
    };
    let (marks, line) = (&block[line..], range.start + line);
    // It can still become the line below the head of a table.
    if self.grows && !self.source[line..].contains('\n') {
      return;
    }
    let dashes = marks.trim_start_matches(|char| char == '>' || is_room(char));
    self.part(line, line - 1..line, &marks[..marks.len() - dashes.len()]);
    // Two would be read as words, and one is a point of a list.
    if dashes == "--" {
      self
        .changes
        .put(range.start + block.len()..range.start + block.len(), "-");
    }
  }

  fn line(&mut self, words: usize, line_break: Range<usize>) {
    let is_text = matches!(self.around.last(), Some(Around::Paragraph | Around::Item(_)));
    if !is_text || self.is_parted || self.links + self.marks > 0 || self.is_in_note() {
      return;
    }
    let source = self.source;
    let line = line_of(source, words);
    let room_at = line + behind_quotes(&source[line..words]);
    let room = room_at..room_at + count(&source[room_at..], is_room);
    let column = self.columns(line, room.clone());
    let (words, below) = source[room.end..].split_once('\n').unwrap_or((&source[room.end..], ""));
    let around = self.around.iter().rev();
    let around = around.take_while(|around| !matches!(around, Around::Quote));
    let items = around.filter_map(|around| match around {
      Around::Item(item) => Some(item),
      _ => None,
    });
    let begins = is_number(words)
      || is_point(words) && items.clone().any(|item| item.is_numbered)
      || is_head_of_table(words, below, self.quotes());
    if !begins {
      return;
    }
    let owner = items.clone().find(|item| item.owns(column));
    let least = owner.map_or(0, |item| item.words);
    self.part(line, line_break, &source[line..room_at]);
    self.is_parted = true;
    if !(least..=least + MOST_ROOM).contains(&column) {
      self.lines_to_move = Some(LinesToMove {
        range: line..line,
        columns: least as isize - column as isize,
      });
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

  fn text(&mut self, range: Range<usize>) {
    let is_all = |mark: u8| self.source[range.clone()].bytes().all(|byte| byte == mark);
    if is_escaped(self.source, range.start) {
      return;
    }
    if is_all(b'`') {
      let made = [
        range.start,
        self.parted_from_above.len(),
        self.changes.len(),
        self.changes_after_the_last_reading.len(),
      ];
      self.before_open_code.get_or_insert(made);
    }
    if !is_all(b'*') {
      return;
    }
    match self.stars.last_mut() {
      Some((before, _)) if before.end == range.start => before.end = range.end,
      _ => self.stars.push((range, self.marks)),
    }
  }

  /// `**Note:**text`: behind a mark of a sentence and right before a letter two stars close nothing.
  fn close_bold(&mut self, end: usize) {
    let source = self.source;
    let mut open = None;
    for (stars, deep) in mem::take(&mut self.stars) {
      let before = source[..stars.start].chars().next_back();
      let after = source[stars.end..end].chars().next();
      let (Some(after), 2) = (after, stars.len()) else {
        continue;
      };
      let is_behind_mark = before.is_some_and(|char| !char.is_alphanumeric() && !char.is_whitespace());
      if open == Some(deep) && is_behind_mark && after.is_alphanumeric() && !is_reckoned(before, 2, Some(after)) {
        open = None;
        // As an entity the letter is a mark of its own for whoever reads the stars, and is shown as before.
        let (instead, long) = match Address::at_start(&source[stars.end..end]) {
          Some(address) => (format!("<{}>", address.plain), address.bytes_written),
          None => (format!("&#{};", u32::from(after)), after.len_utf8()),
        };
        self
          .changes_after_the_last_reading
          .put(stars.end..stars.end + long, instead);
      } else if !after.is_whitespace() && !before.is_some_and(|char| char.is_ascii_alphanumeric()) {
        open = Some(deep);
      }
    }
  }

  fn keep_as_written(&mut self, range: Range<usize>, marks: usize) {
    let source = self.source;
    let inner = range.start + marks..range.end - marks;
    let before = source[..range.start].chars().next_back();
    let after = source[range.end..].chars().next();
    let is_written = match source.as_bytes()[range.start] {
      b'_' => marks == 2 && is_name(&source[inner.clone()]),
      _ => is_power(before, &source[inner.clone()], after) || is_pattern(before, &source[inner.clone()], after),
    };
    if is_written {
      for at in (range.start..inner.start).chain(inner.end..range.end) {
        self.changes.put(at..at, "\\");
      }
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

/// None for a line that goes on with a text and lacks the mark of a quote.
fn behind_so_many_quotes(line: &str, quotes: usize) -> Option<usize> {
  let mut rest = line;
  for _ in 0..quotes {
    rest = rest.trim_start_matches(is_room).strip_prefix('>')?;
    rest = rest.strip_prefix(' ').unwrap_or(rest);
  }
  Some(line.len() - rest.len())
}

fn is_number(words: &str) -> bool {
  let digits = count(words, |char| char.is_ascii_digit());
  (1..=LONGEST_NUMBER).contains(&digits)
    && words[digits..]
      .strip_prefix(['.', ')'])
      .is_some_and(|after| after.starts_with(is_room))
}

fn is_point(words: &str) -> bool {
  let after = words.strip_prefix(['-', '*', '+']);
  after.is_some_and(|after| after.starts_with(is_room) && !after.trim().is_empty())
}

fn is_head_of_table(words: &str, below: &str, quotes: usize) -> bool {
  let below = below.lines().next().unwrap_or_default();
  let Some(below) = behind_so_many_quotes(below, quotes).map(|at| below[at..].trim()) else {
    return false;
  };
  words.contains('|')
    && below.contains('|')
    && below.chars().all(|char| "|:- ".contains(char))
    && matches!(
      read(&format!("{words}\n{below}")).next(),
      Some((Event::Start(Tag::Table(_)), _))
    )
}

pub(super) fn is_name(text: &str) -> bool {
  text.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// `x**2 + y**2`, but not `un**believ**able`.
fn is_power(before: Option<char>, text: &str, after: Option<char>) -> bool {
  let is_letter = |char: Option<char>| char.is_some_and(|char| char.is_ascii_alphanumeric());
  let is_digit = |char: Option<char>| char.is_some_and(|char| char.is_ascii_digit());
  let (first, last) = (text.chars().next(), text.chars().next_back());
  let is_in_words = [before, first, last, after].into_iter().all(is_letter);
  is_in_words && !text.chars().all(char::is_alphabetic) || is_digit(last) && is_digit(after)
}

/// `(a + b)**2` and `(a + b)*c`, but not `(a)**bold**`.
pub(super) fn is_reckoned(before: Option<char>, stars: usize, after: Option<char>) -> bool {
  let is_factor = |char: char| char.is_ascii_digit() || stars == 1 && char.is_ascii_alphabetic();
  matches!(before, Some(')' | ']')) && after.is_some_and(is_factor)
}

/// `**/*.rs` and `src/**/a or tests/**/b`, but not `**src/**`.
fn is_pattern(before: Option<char>, text: &str, after: Option<char>) -> bool {
  let is_folder = text.ends_with('/') && (before == Some('/') || text.starts_with('/') && after == Some('/'));
  is_folder || begins_pattern(text)
}

pub(super) fn begins_pattern(text: &str) -> bool {
  text.starts_with("/*") || text.starts_with("/\\*")
}
