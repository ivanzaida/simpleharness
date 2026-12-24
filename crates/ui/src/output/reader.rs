use std::borrow::Cow;
use std::sync::Arc;
use std::{iter, mem};

use simpleharness_link::visible;

use super::Printed;
use crate::code::LONGEST;
use crate::i18n::Words;
use crate::theme::Shade;

/// So many lines are one text at most, in which blank ones are selected and copied as well.
const LINES: usize = 32;

/// So many characters stand about beside each other. Only for what is not measured yet.
const ACROSS: usize = 80;

const TAB: usize = 8;

/// A code that is longer has lost its end.
const LONGEST_CODE: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Item {
  Top,
  Says(Says),
  Page(Arc<Page>),
  Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Says {
  Before { bytes: u64, not_kept: u64 },
  Gone,
  RestGone,
  Nothing,
  NothingYet,
}

impl Says {
  pub(super) fn text(self, words: &Words) -> Arc<str> {
    match self {
      Self::Before { bytes, not_kept: 0 } => words.t_args("output.not_shown", [("size", words.size(bytes))]),
      Self::Before { bytes, not_kept } => words.t_args(
        "output.not_kept",
        [("size", words.size(bytes)), ("lost", words.size(not_kept))],
      ),
      Self::Gone => words.t("output.gone"),
      Self::RestGone => words.t("output.rest_gone"),
      Self::Nothing => words.t("output.nothing"),
      Self::NothingYet => words.t("output.nothing_yet"),
    }
  }
}

impl Item {
  pub(super) fn page(&self) -> Option<usize> {
    match self {
      Self::Page(page) => Some(page.number),
      _ => None,
    }
  }

  pub(super) fn key(&self) -> String {
    let known_by = match self {
      Self::Page(page) => return page.number.to_string(),
      Self::Top => "top",
      Self::Says(Says::Before { .. }) => "before",
      Self::Says(_) => "after",
      Self::Bottom => "bottom",
    };
    known_by.to_owned()
  }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Page {
  number: usize,
  /// In bytes of all that was printed.
  begins: u64,
  ends: u64,
  lines: usize,
  text: String,
  runs: Vec<Run>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Run {
  Text {
    bytes: usize,
    shade: Shade,
  },
  /// It stands behind a line that has lost its end, and not in the text of the page.
  LeftOut {
    characters: usize,
  },
}

impl Page {
  pub(super) fn runs(&self, words: &Words) -> impl Iterator<Item = (Cow<'_, str>, Shade)> {
    self.runs.iter().scan(0, |at, run| {
      Some(match run {
        Run::Text { bytes, shade } => {
          let begins = mem::replace(at, *at + bytes);
          (self.text[begins..*at].into(), *shade)
        }
        Run::LeftOut { characters } => {
          let says = words.t_count("code.characters_left_out", *characters);
          (format!(" {says}").into(), Shade::Soft)
        }
      })
    })
  }

  pub(super) fn about_so_many_lines(&self) -> usize {
    self.text.len().div_ceil(ACROSS).max(self.lines)
  }

  fn put(&mut self, text: &str, shade: Shade) {
    self.text.push_str(text);
    match self.runs.last_mut() {
      Some(Run::Text { bytes, shade: last }) if *last == shade => *bytes += text.len(),
      _ => self.runs.push(Run::Text {
        bytes: text.len(),
        shade,
      }),
    }
  }
}

pub(super) fn copied(words: &Words, items: &[Item]) -> String {
  let pages = items.iter().filter_map(|item| match item {
    Item::Page(page) => Some(page.runs(words).map(|(text, _)| text).collect::<String>()),
    _ => None,
  });
  pages.collect::<Vec<_>>().join("\n")
}

/// It goes on where it was, so that a long output is not read anew with each piece.
#[derive(Default)]
pub(super) struct Reader {
  items: Arc<Vec<Item>>,
  pages: Vec<Arc<Page>>,
  page: Page,
  line: Line,
  colors: Colors,
  code: Code,
  /// In bytes of all that was printed.
  at: u64,
}

#[derive(Default)]
struct Line {
  cells: Vec<(char, Shade)>,
  column: usize,
  /// It can be longer than what is kept of it.
  long: usize,
}

#[derive(Default)]
struct Colors {
  text: Option<Shade>,
  ground: Option<Shade>,
}

#[derive(Default)]
enum Code {
  #[default]
  None,
  Begins,
  /// `ESC [`, up to a letter.
  Control(String),
  /// `ESC ]` and its like, up to `ESC \` or a bell: the title of a window, the address of a link.
  Text(usize),
  /// Another alphabet, whose name follows.
  Alphabet,
}

impl Reader {
  pub(super) fn read(&mut self, printed: &Printed) -> Arc<Vec<Item>> {
    let end = printed.bytes_before + printed.pieces.iter().map(|piece| piece.len() as u64).sum::<u64>();
    if printed.bytes_before > self.at || end < self.at {
      *self = Self {
        items: mem::take(&mut self.items),
        page: Page {
          begins: printed.bytes_before,
          ..Page::default()
        },
        at: printed.bytes_before,
        ..Self::default()
      };
    }
    let mut begins = printed.bytes_before;
    for piece in &printed.pieces {
      let known = usize::try_from(self.at.saturating_sub(begins)).unwrap_or(usize::MAX);
      for char in piece.get(known..).unwrap_or_default().chars() {
        self.at += char.len_utf8() as u64;
        self.take(char);
      }
      begins += piece.len() as u64;
    }
    let gone = self.pages.partition_point(|page| page.ends <= printed.bytes_before);
    self.pages.drain(..gone);
    let items = self.shown(printed);
    if *self.items != items {
      self.items = Arc::new(items);
    }
    self.items.clone()
  }

  fn shown(&self, printed: &Printed) -> Vec<Item> {
    let mut last = self.page.clone();
    self.line.put_into(&mut last);
    let last = (last.lines > 0).then(|| Arc::new(last));
    let begins = self.pages.first().map_or(self.page.begins, |page| page.begins);
    let before = (begins > 0).then_some(Says::Before {
      bytes: begins,
      not_kept: printed.bytes_not_kept,
    });
    let nothing = self.pages.is_empty() && last.is_none();
    let says = match (printed.is_there, printed.is_gone, printed.is_over) {
      (false, ..) => None,
      (_, true, _) if nothing => Some(Says::Gone),
      (_, true, _) => Some(Says::RestGone),
      (_, _, true) if nothing => Some(Says::Nothing),
      (_, _, false) if nothing => Some(Says::NothingYet),
      _ => None,
    };
    let pages = self.pages.iter().cloned().chain(last).map(Item::Page);
    iter::once(Item::Top)
      .chain(before.map(Item::Says))
      .chain(pages)
      .chain(says.map(Item::Says))
      .chain(iter::once(Item::Bottom))
      .collect()
  }

  fn take(&mut self, char: char) {
    match mem::take(&mut self.code) {
      Code::None => self.print(char),
      Code::Begins => match char {
        '[' => self.code = Code::Control(String::new()),
        ']' | 'P' | 'X' | '^' | '_' => self.code = Code::Text(0),
        ' '..='/' => self.code = Code::Alphabet,
        '0'..='~' => {}
        _ => self.print(char),
      },
      Code::Control(mut written) => match char {
        ' '..='?' if written.len() < LONGEST_CODE => {
          written.push(char);
          self.code = Code::Control(written);
        }
        '@'..='~' => self.obey(&written, char),
        _ => self.print(char),
      },
      Code::Text(long) => match char {
        '\u{7}' | '\u{9c}' => {}
        '\u{1b}' | '\n' => self.print(char),
        _ if long < LONGEST_CODE => self.code = Code::Text(long + 1),
        _ => {}
      },
      Code::Alphabet => {}
    }
  }

  fn print(&mut self, char: char) {
    match char {
      '\u{1b}' => self.code = Code::Begins,
      '\n' => self.end_line(),
      '\r' => self.line.column = 0,
      '\u{8}' => self.line.column = self.line.column.saturating_sub(1),
      '\u{7}' => {}
      '\t' => {
        for _ in 0..TAB - self.line.column % TAB {
          self.line.write(' ', self.colors.shade());
        }
      }
      _ => self.line.write(char, self.colors.shade()),
    }
  }

  fn end_line(&mut self) {
    let line = mem::take(&mut self.line);
    // A blank line counts too.
    self.page.lines += 1;
    if self.page.lines > 1 {
      self.page.put("\n", Shade::Text);
    }
    line.write_into(&mut self.page);
    if self.page.lines == LINES || self.page.text.len() >= LONGEST {
      let next = Page {
        number: self.page.number + 1,
        begins: self.at,
        ..Page::default()
      };
      let mut page = mem::replace(&mut self.page, next);
      page.ends = self.at;
      self.pages.push(Arc::new(page));
    }
  }

  fn obey(&mut self, written: &str, what: char) {
    // The room of a colour can stand between two colons, and nobody writes it.
    let written = written.replace("::", ":");
    let mut numbers = written.split([';', ':']).map(|number| number.parse::<usize>().ok());
    match what {
      'm' => self
        .colors
        .change(&numbers.map(Option::unwrap_or_default).collect::<Vec<_>>()),
      'K' => self.line.erase(numbers.next().flatten().unwrap_or(0)),
      'G' => self.line.column = numbers.next().flatten().unwrap_or(1).clamp(1, LONGEST) - 1,
      'C' => {
        let right = numbers.next().flatten().unwrap_or(1).max(1);
        self.line.column = self
          .line
          .column
          .saturating_add(right)
          .min(LONGEST.max(self.line.column));
      }
      'D' => {
        let left = numbers.next().flatten().unwrap_or(1).max(1);
        self.line.column = self.line.column.saturating_sub(left);
      }
      _ => {}
    }
  }
}

impl Line {
  fn write(&mut self, char: char, shade: Shade) {
    if self.column < LONGEST {
      if self.column >= self.cells.len() {
        self.cells.resize(self.column + 1, (' ', Shade::Text));
      }
      self.cells[self.column] = (char, shade);
    } else if self.cells.len() < LONGEST {
      self.cells.resize(LONGEST, (' ', Shade::Text));
    }
    self.column += 1;
    self.long = self.long.max(self.column);
  }

  fn erase(&mut self, how: usize) {
    match how {
      0 => {
        self.cells.truncate(self.column);
        self.long = self.long.min(self.column);
      }
      1 => {
        let to = self.cells.len().min(self.column + 1);
        self.cells[..to].fill((' ', Shade::Text));
      }
      2 => {
        self.cells.clear();
        self.long = 0;
      }
      _ => {}
    }
  }

  /// One that is not over. If it is blank, nothing is there yet.
  fn put_into(&self, page: &mut Page) {
    if self.long == 0 {
      return;
    }
    page.lines += 1;
    if page.lines > 1 {
      page.put("\n", Shade::Text);
    }
    self.write_into(page);
  }

  fn write_into(&self, page: &mut Page) {
    for same in self.cells.chunk_by(|(_, one), (_, other)| one == other) {
      let text: String = same.iter().map(|(char, _)| char).collect();
      page.put(&visible::written_out(&text), same[0].1);
    }
    if self.long > self.cells.len() {
      let characters = self.long - self.cells.len();
      page.runs.push(Run::LeftOut { characters });
    }
  }
}

impl Colors {
  /// White on red is red with us, for there are no grounds.
  fn shade(&self) -> Shade {
    self.text.or(self.ground).unwrap_or(Shade::Text)
  }

  fn change(&mut self, numbers: &[usize]) {
    let mut numbers = numbers.iter().copied();
    while let Some(number) = numbers.next() {
      match number {
        0 => *self = Self::default(),
        30..=37 | 90..=97 => self.text = of_sixteen(number % 10),
        40..=47 | 100..=107 => self.ground = of_sixteen(number % 10),
        38 => self.text = of_many(&mut numbers),
        48 => self.ground = of_many(&mut numbers),
        39 => self.text = None,
        49 => self.ground = None,
        // Dimmed is not shown: errors come in the same stream.
        _ => {}
      }
    }
  }
}

fn of_sixteen(number: usize) -> Option<Shade> {
  match number {
    1 => Some(Shade::Removed),
    2 => Some(Shade::Added),
    3 => Some(Shade::Attention),
    4..=6 => Some(Shade::Link),
    _ => None,
  }
}

fn of_many(numbers: &mut impl Iterator<Item = usize>) -> Option<Shade> {
  match numbers.next()? {
    5 => match numbers.next()? {
      number @ 0..=15 => of_sixteen(number % 8),
      number @ 16..=231 => {
        let steps = number - 16;
        nearest([steps / 36, steps / 6 % 6, steps % 6].map(|step| step * 51))
      }
      _ => None,
    },
    2 => nearest([numbers.next()?, numbers.next()?, numbers.next()?]),
    _ => None,
  }
}

/// By where it stands in the circle of colours. One that is nearly grey is none.
fn nearest([red, green, blue]: [usize; 3]) -> Option<Shade> {
  let [red, green, blue] = [red, green, blue].map(|part| part.min(255) as f32);
  let most = red.max(green).max(blue);
  let range = most - red.min(green).min(blue);
  if range < 0.2 * 255.0 {
    return None;
  }
  let around = match most {
    _ if most == red => (green - blue) / range,
    _ if most == green => 2.0 + (blue - red) / range,
    _ => 4.0 + (red - green) / range,
  };
  match (around * 60.0).rem_euclid(360.0) {
    20.0..70.0 => Some(Shade::Attention),
    70.0..165.0 => Some(Shade::Added),
    165.0..330.0 => Some(Shade::Link),
    _ => Some(Shade::Removed),
  }
}

#[cfg(test)]
mod tests {
  use std::sync::Arc;

  use lurq::app::App;

  use super::super::Printed;
  use super::{Item, LINES, LONGEST, Reader};
  use crate::i18n::{self, Words};
  use crate::theme::Shade;

  fn words() -> Words {
    let app = App::new();
    i18n::install(&app, &[]);
    Words::of_app(&app)
  }

  fn printed(pieces: &[&str]) -> Printed {
    Printed {
      pieces: pieces.iter().map(|piece| (*piece).into()).collect(),
      is_there: true,
      is_over: true,
      ..Printed::default()
    }
  }

  fn read(pieces: &[&str]) -> Vec<(String, Shade)> {
    runs(&Reader::default().read(&printed(pieces)))
  }

  fn runs(items: &[Item]) -> Vec<(String, Shade)> {
    let words = words();
    let pages = items.iter().filter_map(|item| match item {
      Item::Page(page) => Some(page),
      _ => None,
    });
    pages
      .flat_map(|page| page.runs(&words))
      .map(|(text, shade)| (text.into_owned(), shade))
      .collect()
  }

  fn text(pieces: &[&str]) -> String {
    read(pieces).into_iter().map(|(text, _)| text).collect()
  }

  fn says(items: &[Item]) -> Vec<String> {
    let words = words();
    let says = items.iter().filter_map(|item| match item {
      Item::Says(says) => Some(says.text(&words).to_string()),
      _ => None,
    });
    says.collect()
  }

  #[test]
  fn code_output_has_our_colours() {
    for (code, shade) in [
      ("31", Shade::Removed),
      ("1;32", Shade::Added),
      ("93", Shade::Attention),
      ("34", Shade::Link),
      ("35", Shade::Link),
      ("36", Shade::Link),
      ("90", Shade::Text),
      ("2", Shade::Text),
      ("41;37", Shade::Removed),
      ("38;5;9", Shade::Removed),
      ("38;5;40", Shade::Added),
      ("38;5;244", Shade::Text),
      ("38;2;250;200;20", Shade::Attention),
      ("38:2::30:90:250", Shade::Link),
      ("48;5;196;1", Shade::Removed),
    ] {
      let printed = format!("\u{1b}[{code}mcoloured\u{1b}[0m not");
      let expected = match shade {
        Shade::Text => vec![("coloured not".to_owned(), Shade::Text)],
        _ => vec![("coloured".to_owned(), shade), (" not".to_owned(), Shade::Text)],
      };
      assert_eq!(read(&[&printed]), expected, "{code}");
    }
  }

  #[test]
  fn code_output_leaves_other_codes_out() {
    for (printed, expected) in [
      ("\u{1b}]0;a title\u{7}after", "after"),
      (
        "\u{1b}]8;;https://example.com\u{1b}\\link\u{1b}]8;;\u{1b}\\ after",
        "link after",
      ),
      ("\u{1b}[?25l\u{1b}[2J\u{1b}[1;1Hafter", "after"),
      ("\u{1b}(Bafter\u{1b}=", "after"),
      ("\u{1b}]never ended\nafter", "\nafter"),
      ("\u{1b}[31", ""),
      ("a\u{1}b\u{202e}c", "a\\u{1}b\\u{202E}c"),
      ("bell\u{7}", "bell"),
    ] {
      assert_eq!(text(&[printed]), expected, "{printed:?}");
    }
  }

  #[test]
  fn code_output_writes_over_its_line() {
    for (printed, expected) in [
      ("10%\r50%\r100%\ndone", "100%\ndone"),
      ("a long line\rshort\u{1b}[K\n", "short"),
      ("a long line\r\u{1b}[2Knew", "new"),
      ("abc\u{8}\u{8}X", "aXc"),
      ("abc\u{1b}[1GX\u{1b}[1CY\u{1b}[3DZ", "ZbY"),
      ("one\r\ntwo\r\n", "one\ntwo"),
      ("a\tb", "a       b"),
    ] {
      assert_eq!(text(&[printed]), expected, "{printed:?}");
    }
  }

  #[test]
  fn code_output_reads_on_where_a_piece_ends() {
    let whole = "\u{1b}[31mred\u{1b}[0m\r\nBuild 1/2\rBuild 2/2\n\u{1b}]0;title\u{1b}\\\n\u{1b}[38;5;40mgreen";
    let pieces: Vec<String> = whole.chars().map(String::from).collect();
    let mut reader = Reader::default();
    let mut all = printed(&[]);
    for piece in &pieces {
      all.pieces.push(piece.as_str().into());
      reader.read(&all);
    }
    assert_eq!(runs(&reader.read(&all)), read(&[whole]));
    assert_eq!(
      read(&[whole]),
      [
        ("red".to_owned(), Shade::Removed),
        ("\nBuild 2/2\n\n".to_owned(), Shade::Text),
        ("green".to_owned(), Shade::Added),
      ]
    );
  }

  #[test]
  fn code_output_keeps_what_it_has_read() {
    let mut reader = Reader::default();
    let mut all = printed(&[&"line\n".repeat(LINES + 1)]);
    let before = reader.read(&all);
    assert!(Arc::ptr_eq(&before, &reader.read(&all)), "nothing is new");
    all.pieces.push("more".into());
    let after = reader.read(&all);
    let [Item::Page(before), Item::Page(after)] = [&before[1], &after[1]] else {
      panic!("a page follows the edge");
    };
    assert!(Arc::ptr_eq(before, after), "a page that is full is not made again");
  }

  #[test]
  fn code_output_says_how_much_was_before_it() {
    let mut reader = Reader::default();
    let mut all = printed(&["first\n", "second\n"]);
    assert!(says(&reader.read(&all)).is_empty());
    all.bytes_before = 5_000_000;
    all.pieces = vec!["third\n".into()];
    let items = reader.read(&all);
    assert_eq!(says(&items), ["5 MB before this are not shown"]);
    all.bytes_not_kept = 3_000_000;
    let expected = "5 MB before this are not shown, and 3 MB of them are not kept";
    assert_eq!(says(&reader.read(&all)), [expected]);
    assert_eq!(runs(&items), [("third".to_owned(), Shade::Text)]);

    let mut reader = Reader::default();
    let page = "0123456789\n".repeat(LINES);
    let mut all = printed(&[&page, &page, &page]);
    reader.read(&all);
    all.bytes_before = page.len() as u64;
    all.pieces.remove(0);
    let items = reader.read(&all);
    assert_eq!(says(&items), ["352 bytes before this are not shown"]);
    assert_eq!(runs(&items).len(), 2);
  }

  #[test]
  fn code_output_begins_anew_with_another_program() {
    let mut reader = Reader::default();
    reader.read(&printed(&["\u{1b}[31ma long output\n"]));
    assert_eq!(
      runs(&reader.read(&printed(&["short"]))),
      [("short".to_owned(), Shade::Text)]
    );
  }

  #[test]
  fn code_output_cuts_a_line_that_is_too_long() {
    let line = "x".repeat(LONGEST + 1500);
    let expected = [
      ("x".repeat(LONGEST), Shade::Text),
      (" … 1,500 more characters".to_owned(), Shade::Soft),
    ];
    assert_eq!(read(&[&line]), expected);
    assert_eq!(text(&[&line, "\rshort\u{1b}[K"]), "short");
  }

  #[test]
  fn code_output_says_when_there_is_none() {
    let says_of = |printed: Printed| says(&Reader::default().read(&printed)).join(" ");
    let nothing = printed(&[]);
    assert_eq!(says_of(nothing.clone()), "No output");
    let running = Printed {
      is_over: false,
      ..nothing.clone()
    };
    assert_eq!(says_of(running.clone()), "No output yet");
    let unknown = Printed {
      is_there: false,
      ..running
    };
    assert_eq!(says_of(unknown), "");
    let gone = Printed {
      is_gone: true,
      ..nothing
    };
    assert_eq!(says_of(gone.clone()), "The output is no longer there");
    let rest_gone = Printed {
      pieces: vec!["some".into()],
      ..gone
    };
    assert_eq!(says_of(rest_gone), "The rest is no longer there");
  }
}
