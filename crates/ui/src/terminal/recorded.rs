use std::iter::Peekable;
use std::mem;
use std::str::Chars;
use std::sync::atomic::{AtomicU64, Ordering};

use simpleharness_link::terminal::{Colour, Cursor, Ink, Letters, Look, Modes, Piece, Row, Size, TerminalId, View};

use super::Screen;

/// What was printed once, for the handbook and the tests, which have no runner. It knows lines and the codes for colours.
pub struct Recorded {
  lines: Vec<Vec<(char, Ink)>>,
  cursor: Option<Cursor>,
  modes: Modes,
}

static NUMBER: AtomicU64 = AtomicU64::new(0);

impl Recorded {
  /// The cursor is in a row of the screen.
  pub fn new(printed: &str, cursor: Option<Cursor>, modes: Modes) -> Self {
    let mut ink = Ink::default();
    let lines = printed.split('\n').map(|line| letters(line, &mut ink)).collect();
    Self { lines, cursor, modes }
  }

  pub fn play(&self, screen: &Screen, terminal: TerminalId, size: Size) {
    let look = screen.look(terminal);
    screen.take(&look, self.view(&look, size));
  }

  fn view(&self, look: &Look, size: Size) -> View {
    let rows: Vec<Row> = self.lines.iter().flat_map(|line| wrapped(line, size.columns)).collect();
    let screen = rows.len().saturating_sub(size.rows.into()) as u64;
    let top = look.top.unwrap_or(screen).min(screen);
    let is_in_view = |cursor: &Cursor| u64::from(cursor.row) + screen < top + u64::from(size.rows);
    let cursor = self.cursor.filter(is_in_view).map(|cursor| Cursor {
      row: cursor.row + u16::try_from(screen - top).unwrap_or_default(),
      ..cursor
    });
    View {
      number: NUMBER.fetch_add(1, Ordering::Relaxed),
      size,
      first_kept: 0,
      screen,
      top,
      rows: (0..size.rows)
        .map(|place| {
          (
            place,
            rows.get(top as usize + usize::from(place)).cloned().unwrap_or_default(),
          )
        })
        .collect(),
      cursor,
      title: String::new(),
      modes: self.modes,
    }
  }
}

fn wide(letter: char) -> u16 {
  match letter {
    '\u{1100}'..='\u{115f}' | '\u{2e80}'..='\u{a4cf}' | '\u{ac00}'..='\u{d7a3}' | '\u{f900}'..='\u{faff}' => 2,
    '\u{fe30}'..='\u{fe6f}' | '\u{ff00}'..='\u{ff60}' | '\u{1f300}'..='\u{1faff}' => 2,
    _ => 1,
  }
}

fn wrapped(line: &[(char, Ink)], columns: u16) -> Vec<Row> {
  let mut rows = vec![Row::default()];
  let mut column = 0;
  for (letter, ink) in line {
    let wide = wide(*letter);
    if column + wide > columns {
      if let Some(row) = rows.last_mut() {
        row.wraps = true;
      }
      rows.push(Row::default());
      column = 0;
    }
    column += wide;
    let Some(row) = rows.last_mut() else { continue };
    match row.pieces.last_mut() {
      Some(Piece {
        letters: Letters::Each(text),
        ink: before,
      }) if wide == 1 && before == ink => text.push(*letter),
      _ => row.pieces.push(Piece {
        letters: match wide {
          1 => Letters::Each((*letter).into()),
          _ => Letters::One {
            text: (*letter).into(),
            cells: 2,
          },
        },
        ink: ink.clone(),
      }),
    }
  }
  rows
}

fn letters(line: &str, ink: &mut Ink) -> Vec<(char, Ink)> {
  let mut all = Vec::new();
  let mut line = line.chars().peekable();
  while let Some(letter) = line.next() {
    match letter {
      '\x1b' => inked(ink, &numbers(&mut line)),
      letter => all.push((letter, ink.clone())),
    }
  }
  all
}

/// Between `[` and `m`.
fn numbers(line: &mut Peekable<Chars<'_>>) -> Vec<u8> {
  let code: String = line.by_ref().skip(1).take_while(|letter| *letter != 'm').collect();
  code
    .split(';')
    .map(|number| number.parse().unwrap_or_default())
    .collect()
}

fn inked(ink: &mut Ink, numbers: &[u8]) {
  match *numbers {
    [38, 5, number] => ink.letters = Some(Colour::Number(number)),
    [48, 5, number] => ink.behind = Some(Colour::Number(number)),
    [38, 2, red, green, blue] => ink.letters = Some(Colour::Own(red, green, blue)),
    [48, 2, red, green, blue] => ink.behind = Some(Colour::Own(red, green, blue)),
    _ => {
      for number in numbers {
        match number {
          0 => drop(mem::take(ink)),
          1 => ink.bold = true,
          2 => ink.dim = true,
          3 => ink.italic = true,
          4 => ink.underlined = true,
          7 => ink.reversed = true,
          8 => ink.hidden = true,
          9 => ink.struck = true,
          30..=37 => ink.letters = Some(Colour::Number(number - 30)),
          40..=47 => ink.behind = Some(Colour::Number(number - 40)),
          90..=97 => ink.letters = Some(Colour::Number(number - 82)),
          100..=107 => ink.behind = Some(Colour::Number(number - 92)),
          _ => {}
        }
      }
    }
  }
}
