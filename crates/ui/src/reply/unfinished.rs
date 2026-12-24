use std::borrow::Cow;
use std::ops::Range;

use pulldown_cmark::{Event, Tag, TagEnd};

use super::meant::{begins_pattern, is_name, is_reckoned};
use super::written::{is_block, is_escaped, line_of, read};

const LONGEST_NAME: usize = 200;
/// Of a table without a `|` at the ends of its lines. A line of text can have one as well, and would wait for its end.
const LONGEST_CELL: usize = 200;

pub(crate) fn certain_by_now(source: &str) -> Cow<'_, str> {
  let begins = line_of(source, source.len());
  let last = &source[begins..];
  let ends_in = EndsIn::of(source);
  let is_undecided = match ends_in {
    EndsIn::Code { since } if since < begins => can_be_fence(last),
    EndsIn::Code { .. } => true,
    _ => is_undecided(last),
  };
  let text = if is_undecided { &source[..begins] } else { source };
  match ends_in {
    EndsIn::Code { .. } => Cow::Borrowed(text),
    _ => closed(without_head(text)),
  }
}

enum EndsIn {
  Code { since: usize },
  Table,
  Words,
}

impl EndsIn {
  fn of(text: &str) -> Self {
    let mut ends_in = Self::Words;
    for (event, range) in read(text) {
      if text[range.end..].trim().is_empty() {
        match event {
          Event::Start(Tag::CodeBlock(_)) => ends_in = Self::Code { since: range.start },
          Event::Start(Tag::Table(_)) => ends_in = Self::Table,
          _ => {}
        }
      }
    }
    ends_in
  }
}

fn within(line: &str) -> &str {
  line.trim_start_matches([' ', '\t', '>'])
}

/// With nothing but room so far it can as well, and would be an empty line until then.
fn can_be_fence(line: &str) -> bool {
  let marks = within(line).trim_end();
  marks.trim_matches('`').is_empty() || marks.trim_matches('~').is_empty()
}

/// A line of marks can become a list, a line across, or what makes a heading of the line above it.
fn is_undecided(line: &str) -> bool {
  let mut words = within(line);
  while let Some(after) = without_mark(words) {
    words = after;
  }
  let number = words.trim_start_matches(|char: char| char.is_ascii_digit());
  let is_number = number.len() < words.len() && matches!(number, "" | "." | ")");
  let is_mark = |char: char| char.is_whitespace() || "-=*_#>+|:~`".contains(char);
  let is_task = matches!(words.trim_end(), "[" | "[x" | "[X" | "[ ]" | "[x]" | "[X]");
  let is_note = line.trim_start().starts_with('>') && words.starts_with("[!") && !words.starts_with("[![");
  let is_name = words.starts_with('[')
    && !words.starts_with("[^")
    && words
      .split_once("]:")
      .is_some_and(|(_, address)| !address.trim_start().contains(' '));
  !line.is_empty() && (is_number || words.chars().all(is_mark) || is_task || is_note || is_name)
}

fn without_mark(words: &str) -> Option<&str> {
  let number = words.trim_start_matches(|char: char| char.is_ascii_digit());
  let after = match number.len() < words.len() {
    true => number.strip_prefix(['.', ')'])?,
    false => words.strip_prefix(['-', '*', '+'])?,
  };
  after.strip_prefix([' ', '\t']).map(str::trim_start)
}

/// The first line of a table is one of text until the second has come.
fn without_head(text: &str) -> &str {
  let line = text.strip_suffix('\n').unwrap_or(text);
  let begins = line_of(line, line.len());
  if !line[begins..].contains('|') || matches!(EndsIn::of(text), EndsIn::Table) {
    return text;
  }
  if within(&line[begins..]).starts_with('|') {
    return &text[..begins];
  }
  let last_cell = line.rsplit('|').next().unwrap_or_default();
  match first_wall(text, begins) {
    Some(wall) if last_cell.len() <= LONGEST_CELL => {
      let before = &text[begins..wall];
      &text[..if is_undecided(before) { begins } else { wall }]
    }
    _ => text,
  }
}

fn first_wall(text: &str, since: usize) -> Option<usize> {
  let mut deep = 0;
  read(text).find_map(|(event, range)| {
    match event {
      Event::Start(tag) if can_be_head(&tag) => {}
      Event::Start(_) => deep += 1,
      Event::End(TagEnd::Paragraph | TagEnd::Item | TagEnd::List(_) | TagEnd::BlockQuote(_)) => {}
      Event::End(_) => deep -= 1,
      Event::Text(_) if deep == 0 && range.start >= since => {
        let mut walls = text[range.clone()].match_indices('|').map(|(at, _)| range.start + at);
        return walls.find(|at| !is_escaped(text, *at));
      }
      _ => {}
    }
    None
  })
}

fn can_be_head(tag: &Tag<'_>) -> bool {
  matches!(tag, Tag::Paragraph | Tag::Item | Tag::List(_) | Tag::BlockQuote(_))
}

fn closed(source: &str) -> Cow<'_, str> {
  let text = without_last_marks(source);
  let mut marks: Vec<Range<usize>> = Vec::new();
  let mut end = 0;
  for (event, range) in read(text) {
    match event {
      // The cells that a row still lacks are there already, without a place.
      Event::Start(Tag::TableCell) if range.start >= text.trim_end().len() => break,
      Event::Start(tag) if is_block(&tag) => {
        marks.clear();
        end = range.start;
      }
      Event::Rule => {
        marks.clear();
        end = range.end;
      }
      Event::Text(_) => {
        match marks.last_mut() {
          Some(before) if before.end == range.start && is_same_mark(&text[before.start..range.end]) => {
            before.end = range.end;
          }
          _ if is_mark(&text[range.clone()]) && !is_escaped(text, range.start) => marks.push(range.clone()),
          _ => {}
        }
        end = range.end;
      }
      Event::End(
        TagEnd::Paragraph
        | TagEnd::Heading(_)
        | TagEnd::BlockQuote(_)
        | TagEnd::List(_)
        | TagEnd::Item
        | TagEnd::FootnoteDefinition
        | TagEnd::Table
        | TagEnd::TableHead
        | TagEnd::TableRow
        | TagEnd::TableCell
        | TagEnd::HtmlBlock
        | TagEnd::CodeBlock,
      ) => {}
      _ => end = end.max(range.end),
    }
  }
  let rest = &text[end..];
  let is_over = rest.matches('\n').count() > 1;
  if is_over || !rest.trim().is_empty() {
    let is_between_cells = rest.trim_matches(['|', ' ']).is_empty();
    return Cow::Borrowed(if is_over || is_between_cells { text } else { source });
  }
  Closing { text, end }.close(&marks)
}

/// How the line goes on decides what they are.
fn without_last_marks(source: &str) -> &str {
  let text = source.trim_end_matches(['*', '_', '~', '`']);
  let text = match text.strip_suffix('!') {
    Some(before) if before.ends_with(char::is_whitespace) => before,
    _ => text,
  };
  let slashes = text.len() - text.trim_end_matches('\\').len();
  match slashes % 2 {
    0 => text,
    _ => &text[..text.len() - 1],
  }
}

fn is_mark(text: &str) -> bool {
  is_same_mark(text) || matches!(text, "[" | "![" | "]")
}

fn is_same_mark(text: &str) -> bool {
  ['*', '_', '~', '`']
    .iter()
    .any(|mark| text.trim_matches(*mark).is_empty())
}

struct Closing<'a> {
  text: &'a str,
  end: usize,
}

impl<'a> Closing<'a> {
  fn close(&self, marks: &[Range<usize>]) -> Cow<'a, str> {
    let text = self.text;
    let mut end = text[..self.end].trim_end().len();
    let mut left_out = Vec::new();
    let mut open = Vec::new();
    for (at, mark) in marks.iter().enumerate() {
      let run = &text[mark.clone()];
      let before = text[..mark.start].chars().next_back();
      let is_in_a_word = before.is_some_and(|char| char.is_ascii_alphanumeric());
      if mark.start >= end || is_in_a_word {
        continue;
      }
      let after = &text[mark.end..end.max(mark.end)];
      let goes_on = !after.is_empty() && !after.starts_with(char::is_whitespace);
      let is_written =
        before == Some('/') || begins_pattern(after) || is_reckoned(before, run.len(), after.chars().next());
      if run.starts_with('*') && is_written {
        continue;
      }
      // `[` can begin a link, `**/` a pattern, and `__init` a name.
      let is_undecided = match run {
        "[" | "![" => after.is_empty(),
        "**" => after == "/",
        "__" => !after.is_empty() && is_name(after),
        _ => false,
      };
      if is_undecided {
        end = text[..mark.start].trim_end().len();
        break;
      }
      if !goes_on {
        continue;
      }
      match run {
        "[" | "![" => {
          let closes = marks[at..].iter().find(|mark| &text[(*mark).clone()] == "]");
          if let Some(ends) = self.end_of_words_if_link(mark.end, closes) {
            left_out.push(mark.clone());
            end = end.min(ends);
          }
        }
        "]" | "~" => {}
        _ => open.push(run),
      }
      if run.starts_with('`') {
        break;
      }
    }
    if left_out.is_empty() && open.is_empty() && end == text[..self.end].trim_end().len() {
      return Cow::Borrowed(text);
    }
    let mut closed = String::with_capacity(text.len() + 8);
    let mut taken = 0;
    for left_out in left_out {
      closed += &text[taken..left_out.start];
      taken = left_out.end;
    }
    closed += &text[taken..end];
    closed.extend(open.iter().rev().copied());
    closed += &text[self.end..];
    Cow::Owned(closed)
  }

  fn end_of_words_if_link(&self, words: usize, closes: Option<&Range<usize>>) -> Option<usize> {
    let text = &self.text[..self.end];
    if text[words..].starts_with('^') || text.len() - words > LONGEST_NAME && closes.is_none() {
      return None;
    }
    let Some(closes) = closes else {
      return Some(text.len());
    };
    let after = &text[closes.end..];
    let title = after
      .split_once(char::is_whitespace)
      .map_or("", |(_, title)| title.trim_start());
    let is_address = after.is_empty() || after.starts_with(['(', '[']);
    (is_address && (title.is_empty() || title.starts_with(['"', '\'', '(']))).then_some(closes.start)
  }
}
