use std::ops::RangeInclusive;

use serde::Deserialize;
use simpleharness_core::terminal::screen::Screen;
use simpleharness_link::terminal::{
  Colour, Cursor, Ink, KEPT_LINES, Letters, Look, Modes, Mouse, Piece, Shape, Size, View,
};

use super::{SIZE, lines, text};

const TEN_WIDTHS: &str = include_str!("../recordings/terminal-windows-26300-ten_widths.jsonl");
const HEIGHTS: &str = include_str!("../recordings/terminal-windows-26300-heights.jsonl");
const COLOURS: &str = include_str!("../recordings/terminal-windows-26300-colours.jsonl");
const VIM: &str = include_str!("../recordings/terminal-windows-26300-vim.jsonl");
const LESS: &str = include_str!("../recordings/terminal-windows-26300-less.jsonl");

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Happens {
  Size([u16; 2]),
  Printed(String),
}

fn happens(recording: &str) -> impl Iterator<Item = Happens> {
  recording.lines().map(|line| serde_json::from_str(line).unwrap())
}

fn size([columns, rows]: [u16; 2]) -> Size {
  Size { columns, rows }
}

/// `after` comes after each thing that has happened, and the output in pieces of this length.
fn replays(recording: &str, piece: usize, mut after: impl FnMut(&mut Screen)) -> Screen {
  let mut all = happens(recording);
  let Some(Happens::Size(first)) = all.next() else {
    panic!()
  };
  let mut screen = Screen::new(size(first));
  for happened in all {
    match happened {
      Happens::Size(to) => screen.resize(size(to), true),
      Happens::Printed(text) => text.as_bytes().chunks(piece).for_each(|piece| _ = screen.print(piece)),
    }
    after(&mut screen);
  }
  screen
}

fn look(top: Option<u64>) -> Look {
  Look {
    terminal: 1,
    seen: None,
    top,
  }
}

fn now(screen: &mut Screen) -> View {
  screen.view(look(None)).unwrap()
}

fn shown(screen: &mut Screen) -> Vec<String> {
  now(screen).rows.iter().map(|(_, row)| text(row)).collect()
}

fn everything(screen: &mut Screen) -> Vec<String> {
  let View {
    first_kept,
    screen: last,
    size,
    ..
  } = now(screen);
  let mut views = Vec::new();
  let mut top = first_kept;
  while top < last {
    let mut view = screen.view(look(Some(top))).unwrap();
    view.rows.truncate((last - top) as usize);
    views.push(view);
    top += u64::from(size.rows);
  }
  views.push(now(screen));
  lines(&views)
}

fn ferries(number: usize) -> String {
  const WORDS: [&str; 6] = ["ferry", "причал", "港", "tide", "🚢", "harbour"];
  let words = (0..8).map(|at| WORDS[(number + at) % 6]);
  format!("line {number:02} {}", words.collect::<Vec<_>>().join(" "))
}

fn ferries_and_more() -> Vec<String> {
  let more = (1..=30).map(|number| format!("more {number:02} {}", ["timetable"; 6].join(" ")));
  let typed = "$ more".to_owned();
  (1..=60)
    .map(ferries)
    .chain([typed])
    .chain(more)
    .chain(["$".into()])
    .collect()
}

#[test]
fn terminal_has_each_line_once_after_ten_other_widths() {
  for piece in [1, 7, 64 * 1024] {
    let mut screen = replays(TEN_WIDTHS, piece, |screen| {
      let all = everything(screen);
      for number in 1..=60 {
        let line = ferries(number);
        let times = all.iter().filter(|there| **there == line).count();
        assert_eq!(times, 1, "{line} in {:?}, pieces of {piece}: {all:#?}", screen.size());
      }
    });
    assert_eq!(everything(&mut screen), ferries_and_more());
  }
}

#[test]
fn terminal_has_each_line_once_after_a_few_rows_and_many_again() {
  let mut has_lines = false;
  let mut screen = replays(HEIGHTS, 64, |screen| {
    let all = everything(screen);
    has_lines |= all.iter().any(|line| line == "line 60");
    let printed: Vec<_> = all.iter().filter(|line| line.starts_with("line ")).collect();
    let is_whole = printed
      .iter()
      .zip(1..)
      .all(|(line, number)| **line == format!("line {number}"));
    assert!(
      is_whole && printed.len() == if has_lines { 60 } else { 0 },
      "{:?}: {all:#?}",
      screen.size()
    );
  });
  assert!(has_lines);
  assert_eq!(everything(&mut screen).len(), 63);
}

#[test]
fn terminal_takes_what_has_changed_while_the_console_printed_again() {
  let mut screen = Screen::new(SIZE);
  screen.print(b"\x1b[7mnorth\x1b[0m\r\nsouth\r\n>");
  screen.resize(Size { columns: 60, rows: 24 }, true);
  screen.print(b"\x1b[?25l\x1b[Hnorth\x1b[K\r\n\x1b[7msouth\x1b[0m\x1b[K\r\n> x\x1b[K\x1b[?25h");
  let view = now(&mut screen);
  let is_reversed = |row: usize| view.rows[row].1.pieces[0].ink.reversed;
  assert!(!is_reversed(0) && is_reversed(1));
  assert_eq!(text(&view.rows[2].1), "> x");
}

/// Something is printed between the new size and the screen that the console prints for it.
#[test]
fn terminal_loses_no_line_that_goes_up_while_the_console_prints_again() {
  let printed = |lines: RangeInclusive<u32>| lines.map(|number| format!("line {number}"));
  for more in [1, 4, 9, 12] {
    let mut screen = Screen::new(SIZE);
    screen.print(printed(1..=60).collect::<Vec<_>>().join("\r\n").as_bytes());
    screen.resize(Size { columns: 20, rows: 9 }, true);
    let last = 60 + more;
    let rows: Vec<_> = printed(last - 8..=last).map(|line| format!("{line}\x1b[K")).collect();
    let scrolls = "\n".repeat(more as usize);
    let rows = rows.join("\r\n");
    screen.print(format!("\x1b[?25l\x1b[8;9;20t\x1b[9;1H{scrolls}\x1b[H{rows}\x1b[?25h").as_bytes());
    assert!(!screen.is_waiting());
    // The console tells nobody what has come and gone again meanwhile.
    let never_told = 61..=last - 9;
    let all = (1..=last).filter(|number| !never_told.contains(number));
    assert_eq!(
      everything(&mut screen),
      all.map(|number| format!("line {number}")).collect::<Vec<_>>(),
      "{more}"
    );
  }
}

#[test]
fn terminal_tells_a_task_each_line_once_whatever_the_width() {
  for begins_after in [0, 1, 5] {
    let (mut told, mut happened, mut transcript) = (String::new(), 0, 0);
    let mut screen = replays(TEN_WIDTHS, 1000, |screen| {
      if happened == begins_after {
        transcript = screen.begins_transcript();
      }
      happened += 1;
      told.push_str(&screen.told(transcript, false));
    });
    told.push_str(&screen.told(transcript, true));
    assert_eq!(screen.told(transcript, true), "");
    let told = told.split('\n').map(|line| line.rsplit("\r\x1b[K").next().unwrap());
    assert_eq!(told.collect::<Vec<_>>(), ferries_and_more(), "after {begins_after}");
  }
}

#[test]
fn terminal_shows_colours_and_letters_of_every_kind() {
  let mut screen = replays(COLOURS, 1, |_| {});
  let view = now(&mut screen);
  let pieces = |row: usize| {
    let pieces = view.rows[row].1.pieces.iter();
    pieces
      .map(|Piece { letters, ink }| (letters.clone(), ink.clone()))
      .collect::<Vec<_>>()
  };
  let each = |text: &str, ink: Ink| (Letters::Each(text.into()), ink);
  let plain = Ink::default;
  let number = |number| Some(Colour::Number(number));
  let expected = [
    each(
      "red",
      Ink {
        letters: number(1),
        ..plain()
      },
    ),
    each(
      "bold green",
      Ink {
        letters: number(2),
        bold: true,
        underlined: true,
        ..plain()
      },
    ),
    each(
      "orange",
      Ink {
        letters: number(208),
        ..plain()
      },
    ),
    each(
      "own",
      Ink {
        behind: Some(Colour::Own(10, 20, 30)),
        ..plain()
      },
    ),
    each(
      "turned",
      Ink {
        reversed: true,
        ..plain()
      },
    ),
    each("dim", Ink { dim: true, ..plain() }),
    each(
      "slanted",
      Ink {
        italic: true,
        ..plain()
      },
    ),
    each(
      "struck",
      Ink {
        struck: true,
        ..plain()
      },
    ),
  ];
  let first = pieces(0).into_iter().filter_map(|(letters, ink)| match letters {
    Letters::Each(text) if text.trim().is_empty() => None,
    Letters::Each(text) => Some((Letters::Each(text.trim().into()), ink)),
    one => Some((one, ink)),
  });
  assert_eq!(first.collect::<Vec<_>>(), expected);
  assert_eq!(text(&view.rows[1].1), "Паром отходит в 10:45");
  assert_eq!(text(&view.rows[2].1), "港へ 🚢 👍🏽 e\u{301}");
  let wide = |text: &str| {
    (
      Letters::One {
        text: text.into(),
        cells: 2,
      },
      plain(),
    )
  };
  assert_eq!(pieces(2)[..2], [wide("港"), wide("へ")]);
  assert!(pieces(2).contains(&wide("🚢")));
  let link = Some("https://ferries.example/".into());
  assert_eq!(pieces(3)[0], each("timetable", Ink { link, ..plain() }));
  assert_eq!(text(&view.rows[4].1), "100%");
}

#[test]
fn terminal_shows_vim_and_what_was_there_before_it() {
  let mut seen = Vec::new();
  let mut screen = replays(VIM, 5, |screen| seen.push(now(screen)));
  assert!(seen[0].modes.fills_screen && seen[0].modes.arrows_of_program);
  assert_eq!(text(&seen[0].rows[0].1), "departure 1");
  let writes = &seen[1];
  assert_eq!(text(&writes.rows[0].1), "hello departure 1");
  assert!(text(&writes.rows[11].1).starts_with("-- INSERT --"));
  assert_eq!(
    writes.rows[11].1.pieces[0].ink,
    Ink {
      bold: true,
      ..Ink::default()
    }
  );
  let cursor = writes.cursor.unwrap();
  assert_eq!((cursor.row, cursor.column), (0, 6));
  let after = now(&mut screen);
  assert_eq!(after.modes, Modes::default());
  assert_eq!((after.first_kept, after.screen), (0, 0));
  assert!(shown(&mut screen).iter().all(String::is_empty));
}

#[test]
fn terminal_shows_less_in_another_size_too() {
  let mut seen = Vec::new();
  replays(LESS, 64, |screen| seen.push(shown(screen)));
  assert_eq!(seen[0][0], "departure 1");
  assert_eq!(seen[1][0], "departure 12");
  let smaller = seen
    .iter()
    .rfind(|rows| rows.len() == 10 && !rows[0].is_empty())
    .unwrap();
  assert!(smaller[0].starts_with("departure "), "{smaller:?}");
}

#[test]
fn terminal_says_what_differs_from_the_view_that_was_seen() {
  let mut screen = Screen::new(SIZE);
  screen.print(b"one\r\ntwo\r\n");
  let first = now(&mut screen);
  assert_eq!(first.rows.len(), 24);
  let seen = |view: &View| Look {
    seen: Some(view.number),
    ..look(None)
  };
  assert_eq!(screen.view(seen(&first)), None);
  screen.print(b"three");
  let second = screen.view(seen(&first)).unwrap();
  assert!(second.number > first.number);
  assert_eq!(second.rows.iter().map(|(row, _)| *row).collect::<Vec<_>>(), [2]);
  let cursor = Cursor {
    row: 2,
    column: 5,
    shape: Shape::Block,
    blinks: false,
  };
  assert_eq!(second.cursor, Some(cursor));
  // It is written anew as it was.
  screen.print(b"\rthree");
  assert_eq!(screen.view(seen(&second)), None);
  screen.print(b"\x1b[?25l\x1b]0;ferries\x07");
  let third = screen.view(seen(&second)).unwrap();
  assert_eq!((third.rows.len(), third.cursor, &*third.title), (0, None, "ferries"));
  for _ in 0..20 {
    screen.print(b"x");
    now(&mut screen);
  }
  assert_eq!(
    screen.view(seen(&third)).unwrap().rows.len(),
    24,
    "nobody knows it any more"
  );
}

#[test]
fn terminal_keeps_ten_thousand_lines_and_their_numbers() {
  let mut screen = Screen::new(SIZE);
  for number in 0..100 {
    screen.print(format!("{number}\r\n").as_bytes());
  }
  let reads = |screen: &mut Screen, line: u64| {
    let view = screen.view(look(Some(line))).unwrap();
    (view.top, text(&view.rows[0].1))
  };
  assert_eq!(reads(&mut screen, 30), (30, "30".into()));
  let all: String = (100..50_000).map(|number| format!("{number}\r\n")).collect();
  screen.print(all.as_bytes());
  let view = now(&mut screen);
  // The last row is empty, for the cursor is there.
  assert_eq!(view.screen, 50_001 - 24);
  assert_eq!(view.first_kept, view.screen - KEPT_LINES as u64);
  assert_eq!(reads(&mut screen, 45_000), (45_000, "45000".into()));
  assert_eq!(reads(&mut screen, 30), (view.first_kept, view.first_kept.to_string()));

  let transcript = screen.begins_transcript();
  screen.print(b"one more\r\n");
  let told = screen.told(transcript, false);
  let kept = (view.first_kept..50_000).map(|number| number.to_string());
  assert!(
    told
      .lines()
      .eq(kept.chain(["one more".into()]).collect::<Vec<_>>().iter())
  );
}

#[test]
fn terminal_says_how_a_program_wants_its_keys() {
  let mut screen = Screen::new(SIZE);
  assert!(!screen.marks_pasted());
  assert_eq!(screen.print(b"\x1b[?2004h\x1b[6n"), "\x1b[1;1R");
  assert!(screen.marks_pasted());
  screen.print(b"\x1b[?1000h");
  assert_eq!(
    now(&mut screen).modes.mouse,
    Mouse::None,
    "not in a way that it is asked for"
  );
  screen.print(b"\x1b[?1006h\x1b[?1002h\x1b[?1049h\x1b=");
  let modes = now(&mut screen).modes;
  assert_eq!(modes.mouse, Mouse::Drags);
  assert!(modes.keypad_of_program && modes.fills_screen && modes.wheel_is_arrows);
}

#[test]
fn terminal_tells_a_task_what_stays_of_a_line_and_nothing_of_the_second_screen() {
  let mut screen = Screen::new(SIZE);
  screen.print(b"before\r\n\x1b[31mred\x1b[0m\r\n10%");
  let transcript = screen.begins_transcript();
  let red = "\x1b[0;38;5;1mred\x1b[0m";
  assert_eq!(screen.told(transcript, false), format!("before\n{red}\n10%"));
  screen.print(b" of it");
  assert_eq!(screen.told(transcript, false), " of it");
  screen.print(b"\r100%\x1b[K\r\n\x1b[?10");
  screen.print(b"49hvim\x1b[?1049lafter\r\n");
  assert_eq!(screen.told(transcript, false), "\r\x1b[K100%\nafter\n");
  // Three rows up, over what was told.
  screen.print(b"\x1b[2Aall\x1b[K\x1b[2B\r");
  assert_eq!(screen.told(transcript, true), "all\n");
  let other = screen.begins_transcript();
  assert_eq!(screen.told(transcript, true), "", "somebody else has it now");
  assert_eq!(screen.told(other, true), format!("before\n{red}\nall\nafter"));

  let mut screen = Screen::new(SIZE);
  screen.print(b"before\r\n\x1b[?1049h\x1b[3;3Hvim");
  let view = now(&mut screen);
  let transcript = screen.begins_transcript();
  assert_eq!(now(&mut screen).rows, view.rows);
  assert_eq!(screen.told(transcript, false), "before\n");
  screen.print(b"\x1b[?1049lafter");
  assert_eq!(screen.told(transcript, true), "after");

  let mut screen = Screen::new(SIZE);
  screen.print("token \x1b[8mse\u{301}cr港🚢et\x1b[28m.\r\n\x1b[8mharbour\x1b[0m\r\n\x1b[8;41mred".as_bytes());
  let transcript = screen.begins_transcript();
  let red = "\x1b[0;48;5;1m   \x1b[0m";
  assert_eq!(
    screen.told(transcript, true),
    format!("token {}.\n\n{red}", " ".repeat(10))
  );
}

#[test]
fn terminal_is_read_in_whole_lines_from_the_last_one() {
  let mut screen = Screen::new(Size { columns: 10, rows: 3 });
  screen.print("first\r\nsecond\r\nlong \x1b[31mred\x1b[0m lines of text\r\n\x1b[8mhidden\x1b[0m>".as_bytes());
  let read = |lines| {
    let passage = screen.passage(lines);
    (
      passage.text.replace("\x1b[0;38;5;1m", "").replace("\x1b[0m", ""),
      passage.goes_on_above,
    )
  };
  // The screen begins in the middle of the long line.
  let long = "long red lines of text\n      >\n";
  assert_eq!(read(None), (long.into(), true));
  assert_eq!(read(Some(1)), ("      >\n".into(), true));
  assert_eq!(read(Some(3)), (format!("second\n{long}"), true));
  assert_eq!(read(Some(100)), (format!("first\nsecond\n{long}"), false));
  screen.print(b"\x1b[?1049h\x1b[2J\x1b[Hon top");
  let passage = screen.passage(Some(100));
  assert_eq!((passage.text.as_str(), passage.goes_on_above), ("on top\n", false));
}
