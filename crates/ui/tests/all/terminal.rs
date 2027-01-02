use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::app::events::{ClipboardContent, ImeEvent, MouseButton};
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::dimension::Dimension;
use simpleharness_link::question::Who;
use simpleharness_link::terminal::{Cursor, Input, Modes, Mouse, Running, Runs, Shape, Shell, Size, Types};
use simpleharness_link::told::Told;
use simpleharness_ui::keys::{IS_A_MAC, Stroke};
use simpleharness_ui::terminal::{AboveTask, Closes, Closing, Does, Recorded, Screen as Kept, Terminal};

use crate::support::Screen;

const WIDE: u32 = 400;
const HIGH: u32 = 400;
/// Where the first cell begins: the line above is 36 high, and the screen has 16 beside it and 12 above.
const LEFT: f32 = 16.0;
const TOP: f32 = 48.0;
const CELL: f32 = 7.2;
const LINE: f32 = 18.0;

type Heard = Arc<Mutex<Vec<Does>>>;

struct Stage {
  screen: Screen,
  kept: Kept,
  size: Signal<Size>,
  recorded: Arc<Mutex<Recorded>>,
  shows: Signal<Terminal>,
  heard: Heard,
}

fn recorded(printed: &str) -> Recorded {
  recorded_in(printed, Modes::default())
}

fn recorded_in(printed: &str, modes: Modes) -> Recorded {
  let cursor = Cursor {
    row: 1,
    column: 2,
    shape: Shape::Block,
    blinks: false,
  };
  Recorded::new(printed, Some(cursor), modes)
}

impl Stage {
  fn new(printed: Recorded) -> Self {
    Self::on(printed, false)
  }

  fn on(printed: Recorded, is_a_mac: bool) -> Self {
    let (kept, heard, recorded) = (Kept::default(), Heard::default(), Arc::new(Mutex::new(printed)));
    let size = Signal::new(Size { columns: 0, rows: 0 });
    let on_press = {
      let (kept, heard, recorded, size) = (kept.clone(), heard.clone(), recorded.clone(), size.clone());
      move |does: Does| {
        if let Does::Fits(fits) = does {
          size.set(fits);
        }
        if matches!(does, Does::Fits(_) | Does::Looks) {
          recorded.lock().unwrap().play(&kept, 1, size.get_untracked());
        }
        heard.lock().unwrap().push(does);
      }
    };
    let shows = Signal::new(Terminal {
      folder: r"E:\code\ferry-times".into(),
      shell: Shell::Works(Runs::Nothing),
      types: Types::All,
      screen: kept.clone(),
      asks_for_focus: 1,
      closing: None,
      is_a_mac,
      on_press: Arc::new(on_press),
    });
    let screen = Screen::of((WIDE, HIGH), {
      let shows = shows.clone();
      move |_| {
        Column::new()
          .size(WIDE as f32, Dimension::Pct(100.0))
          .child(shows.get())
          .into()
      }
    });
    let mut stage = Self {
      screen,
      kept,
      size,
      recorded,
      shows,
      heard,
    };
    stage.screen.settle();
    stage
  }

  fn change(&mut self, change: impl FnOnce(&mut Terminal)) {
    self.shows.update(change);
    self.screen.settle();
  }

  fn prints(&mut self, printed: Recorded) {
    printed.play(&self.kept, 1, self.size.get_untracked());
    *self.recorded.lock().unwrap() = printed;
    self.screen.settle();
  }

  fn hears(&mut self, does: impl FnOnce(&mut Screen)) -> Vec<Does> {
    self.heard.lock().unwrap().clear();
    does(&mut self.screen);
    self.screen.settle();
    self.heard.lock().unwrap().clone()
  }

  fn types(&mut self, does: impl FnOnce(&mut Screen)) -> Vec<String> {
    let all = self.hears(does).into_iter().filter_map(|does| match does {
      Does::Types(Input::Typed(text)) => Some(text),
      _ => None,
    });
    all.collect()
  }

  fn stroke(&mut self, written: &str, is_a_mac: bool) -> Vec<Does> {
    self.hears(|screen| screen.stroke(Stroke::on(written, is_a_mac)))
  }

  /// Control on a Mac, which is no key of its shortcuts.
  fn interrupts(&mut self) -> Vec<Does> {
    self.stroke("Ctrl+C", false)
  }
}

fn cell(column: u16, row: u16) -> (f32, f32) {
  (
    LEFT + f32::from(column) * CELL + 1.0,
    TOP + (f32::from(row) + 0.5) * LINE,
  )
}

fn typed(text: &str) -> Does {
  Does::Types(Input::Typed(text.into()))
}

fn runs(since: u64, programs: u32) -> Runs {
  Runs::Programs(Running {
    command: r"target\debug\ferry-times.exe harbour.csv".into(),
    programs,
    since,
  })
}

fn lines(many: usize) -> String {
  let lines: Vec<String> = (0..many).map(|line| format!("line {line}")).collect();
  lines.join("\n")
}

#[test]
fn terminal_says_how_much_fits_once_an_edge_stands_still() {
  let mut stage = Stage::new(recorded("one"));
  let first = Does::Fits(Size { columns: 51, rows: 18 });
  assert_eq!(*stage.heard.lock().unwrap(), [first]);
  let heard = stage.hears(|screen| {
    for higher in 1..=5 {
      screen.resize(WIDE, HIGH + higher * 20);
    }
    assert!(screen.is_there("terminal-screen"));
  });
  let heard = match heard.is_empty() {
    true => stage.hears(|screen| screen.wait(Duration::from_millis(150))),
    false => heard,
  };
  assert_eq!(heard, [Does::Fits(Size { columns: 51, rows: 24 })]);
}

#[test]
fn terminal_keeps_all_keys_but_f6() {
  let mut stage = Stage::new(recorded("one"));
  let passed = Arc::new(Mutex::new(Vec::new()));
  let _listening: Vec<_> = ["Ctrl+Enter", "Ctrl+K", "F6", "Esc"]
    .map(|key| {
      let passed = passed.clone();
      stage.screen.keys.listen(key, move || {
        passed.lock().unwrap().push(key);
        true
      })
    })
    .into();
  let said = stage.types(|screen| {
    for key in ["a", "Ctrl+Enter", "Ctrl+K", "Esc", "Tab", "F5", "F6"] {
      screen.stroke(Stroke::on(key, false));
    }
  });
  assert_eq!(said, ["a", "\n", "\x0b", "\x1b", "\t", "\x1b[15~"]);
  assert_eq!(*passed.lock().unwrap(), ["F6"]);
  assert_eq!(stage.screen.focus().as_deref(), Some("terminal-screen"));
}

#[test]
fn terminal_hears_no_key_that_was_held_for_something_else() {
  let mut stage = Stage::new(recorded("one"));
  stage.change(|terminal| terminal.types = Types::OnlyThePerson);
  let heard = stage.hears(|screen| {
    screen.begins_to_write_in("terminal-strip-button");
    screen.hold_key("Enter");
    screen.settle();
    screen.hold("Enter", 3);
  });
  assert_eq!(heard, [Does::GiveBack]);
  assert_eq!(stage.types(|screen| screen.hold("x", 3)), ["x", "x", "x"]);
}

#[test]
fn ctrl_c_copies_what_is_selected_and_else_interrupts() {
  for is_a_mac in [false, true] {
    let mut stage = Stage::on(recorded("first line\nsecond"), is_a_mac);
    stage.hears(|screen| screen.drag(cell(0, 0), cell(5, 0)));
    if is_a_mac {
      assert_eq!(stage.interrupts(), [typed("\x03")]);
      stage.hears(|screen| screen.drag(cell(0, 0), cell(5, 0)));
    }
    assert_eq!(stage.stroke("Ctrl+C", is_a_mac), []);
    assert_eq!(stage.screen.copied().as_deref(), Some("first"), "{is_a_mac}");
    let again = if is_a_mac { vec![] } else { vec![typed("\x03")] };
    assert_eq!(stage.stroke("Ctrl+C", is_a_mac), again);
  }
}

#[test]
fn a_copy_never_interrupts() {
  let mut stage = Stage::on(recorded("first line\nsecond"), IS_A_MAC);
  stage.hears(|screen| screen.drag(cell(0, 0), cell(5, 0)));
  assert_eq!(stage.hears(|screen| screen.hold("Ctrl+C", 3)), []);
  assert_eq!(stage.screen.copied().as_deref(), Some("first"));
  stage.hears(|screen| screen.drag(cell(0, 0), cell(5, 0)));
  let heard = stage.hears(|screen| {
    for key in ["Ctrl+C", "Shift", "Ctrl+C", "Ctrl+Shift+C", "C"] {
      screen.hold_key(key);
    }
    screen.let_go_of("Shift");
    screen.let_go_of("Ctrl+C");
  });
  assert_eq!(heard, [], "a modifier that goes down meanwhile changes nothing");
  stage.hears(|screen| screen.drag(cell(20, 1), cell(30, 1)));
  assert_eq!(stage.stroke("Ctrl+C", IS_A_MAC), []);
  assert_eq!(stage.screen.copied().as_deref(), Some("first"));
  assert_eq!(stage.interrupts(), [typed("\x03")]);
}

#[test]
fn what_is_pasted_is_told_from_what_is_typed() {
  for is_a_mac in [false, true] {
    let mut stage = Stage::on(recorded("one"), is_a_mac);
    stage.hears(|screen| screen.paste(ClipboardContent::text("ls\nrm\x1b[201~")));
    let pasted = [Does::Types(Input::Pasted("ls\nrm\x1b[201~".into()))];
    assert_eq!(stage.stroke("Ctrl+V", is_a_mac), pasted);
  }
}

#[test]
fn an_input_method_composes_at_the_cursor() {
  let mut stage = Stage::new(recorded("one\n> "));
  let heard = stage.hears(|screen| {
    screen.compose(ImeEvent::Preedit {
      text: "みなと".into(),
      cursor: None,
    });
  });
  assert_eq!(heard, []);
  let composed = stage.screen.bounds("terminal-composed");
  assert!((composed.x - LEFT - 2.0 * CELL).abs() < 0.5, "{composed:?}");
  assert_eq!(composed.y, TOP + LINE);
  let heard = stage.hears(|screen| screen.compose(ImeEvent::Commit("港".into())));
  assert_eq!(heard, [typed("港")]);
  assert!(!stage.screen.is_there("terminal-composed"));
}

#[test]
fn the_wheel_scrolls_back_and_a_key_returns_to_the_end() {
  let mut stage = Stage::new(recorded(&lines(50)));
  assert!(stage.screen.shows("line 49"));
  assert_eq!(
    stage.hears(|screen| screen.turn_wheel("terminal-screen", -40.0)),
    [Does::Looks]
  );
  assert!(stage.screen.shows("line 29") && !stage.screen.shows("line 49"));
  stage.prints(recorded(&lines(60)));
  assert!(stage.screen.shows("line 29"));
  assert_eq!(stage.hears(|screen| screen.key("x")), [Does::Looks, typed("x")]);
  assert!(stage.screen.shows("line 59"));
}

#[test]
fn the_wheel_and_the_pointer_go_to_a_program_that_wants_them() {
  let of_less = Modes {
    fills_screen: true,
    wheel_is_arrows: true,
    ..Modes::default()
  };
  let mut stage = Stage::new(recorded_in("one", of_less));
  assert_eq!(
    stage.types(|screen| screen.turn_wheel("terminal-screen", 40.0)),
    ["\x1b[B\x1b[B\x1b[B"]
  );
  let of_vim = Modes {
    mouse: Mouse::Drags,
    ..of_less
  };
  stage.prints(recorded_in("one", of_vim));
  let (x, y) = stage.screen.bounds("terminal-screen").center();
  let (column, row) = (((x - LEFT) / CELL) as u16 + 1, ((y - TOP) / LINE) as u16 + 1);
  assert_eq!(
    stage.types(|screen| screen.turn_wheel("terminal-screen", -40.0)),
    [format!("\x1b[<64;{column};{row}M")]
  );
  assert_eq!(
    stage.types(|screen| screen.drag(cell(1, 0), cell(3, 2))),
    ["\x1b[<0;2;1M", "\x1b[<32;4;3M", "\x1b[<0;4;3m"]
  );
}

#[test]
fn one_selects_on_past_the_edge() {
  let mut stage = Stage::new(recorded(&lines(60)));
  let (x, y) = cell(0, 17);
  stage.hears(|screen| {
    screen.click_at(x, y, MouseButton::Left, 0);
    screen.hold_down("terminal-screen");
    screen.hover_at(x, TOP - 30.0);
  });
  for _ in 0..5 {
    stage.screen.wait(Duration::from_millis(60));
  }
  let heard = stage.hears(|screen| screen.let_go_at(x, TOP - 30.0));
  assert!(!heard.iter().any(|does| matches!(does, Does::Types(_))));
  stage.stroke("Ctrl+C", false);
  let copied = stage.screen.copied().unwrap();
  let copied: Vec<&str> = copied.lines().collect();
  let first: usize = copied[0].trim_start_matches("line ").parse().unwrap();
  assert!(first < 42, "{copied:?}");
  for (place, line) in copied[..copied.len() - 1].iter().enumerate() {
    assert_eq!(*line, format!("line {}", first + place));
  }
}

#[test]
fn what_runs_for_two_seconds_can_go_to_the_background() {
  let mut stage = Stage::new(recorded("one"));
  assert_eq!(stage.screen.texts().matches("You and agents").count(), 1);
  let now = stage.screen.backstage.clock.now();
  stage.change(|terminal| terminal.shell = Shell::Works(runs(now, 1)));
  assert!(!stage.screen.is_there("terminal-to-background"));
  stage.screen.wait(Duration::from_millis(2100));
  stage.screen.settle();
  assert!(!stage.screen.shows("You and agents"));
  stage.screen.picture("terminal-runs");
  let heard = stage.hears(|screen| screen.click("terminal-to-background"));
  assert_eq!(heard, [Does::ToBackground]);
  assert_eq!(stage.screen.focus().as_deref(), Some("terminal-screen"));
  stage.change(|terminal| terminal.shell = Shell::Works(Runs::Nothing));
  assert!(!stage.screen.is_there("terminal-to-background"));
  stage.change(|terminal| terminal.shell = Shell::Works(runs(now - 5000, 1)));
  assert!(stage.screen.is_there("terminal-to-background"));
  stage.change(|terminal| terminal.shell = Shell::Works(Runs::Unknown));
  assert!(stage.screen.is_there("terminal-to-background"));
  let next = stage.screen.backstage.clock.now();
  stage.change(|terminal| terminal.shell = Shell::Works(runs(next, 1)));
  assert!(!stage.screen.is_there("terminal-to-background"));
  stage.screen.wait(Duration::from_millis(2100));
  assert!(stage.screen.is_there("terminal-to-background"));
}

#[test]
fn closing_asks_what_becomes_of_what_runs() {
  let asks = |runs: Runs| {
    let mut stage = Stage::new(recorded("one"));
    stage.change(|terminal| {
      terminal.shell = Shell::Works(runs.clone());
      terminal.closing = Some(Closing {
        runs,
        asks_for_focus: 1,
      });
    });
    stage
  };
  for (key, answer) in [("Enter", Closes::InBackground), ("Esc", Closes::Keep)] {
    let mut stage = asks(runs(0, 1));
    assert!(
      stage
        .screen
        .shows("ferry-times is still running. Closing the terminal ends it.")
    );
    assert!(!stage.screen.is_there("terminal-to-background"));
    assert_eq!(stage.screen.focus().as_deref(), Some("terminal-close-to-background"));
    assert_eq!(stage.hears(|screen| screen.key(key)), [Does::Closes(answer)]);
    let (x, y) = (LEFT, HIGH as f32 - 10.0);
    let heard = stage.hears(|screen| {
      screen.begins_to_write_in("terminal-close-and-end");
      screen.click_at(x, y, MouseButton::Left, 1);
      screen.key(key);
    });
    assert_eq!(heard, [Does::Closes(answer)], "after a press beside the question");
  }
  let mut stage = asks(runs(0, 3));
  assert!(
    stage
      .screen
      .shows("3 programs are still running. Closing the terminal ends them.")
  );
  stage.screen.picture("terminal-closing");
  let buttons = [
    "terminal-close-to-background",
    "terminal-keep-open",
    "terminal-close-and-end",
  ];
  for (key, order) in [("Tab", [1, 2, 0, 1, 2, 0]), ("Shift+Tab", [2, 1, 0, 2, 1, 0])] {
    for to in order {
      stage.screen.key(key);
      assert_eq!(stage.screen.focus().as_deref(), Some(buttons[to]), "{key}");
    }
  }
  let heard = stage.hears(|screen| screen.click("terminal-close-and-end"));
  assert_eq!(heard, [Does::Closes(Closes::AndEnds)]);
  let heard = stage.hears(|screen| {
    screen.begins_to_write_in("terminal-close-and-end");
    for key in ["Ctrl+Enter", "Ctrl+Space", "Shift+Enter", "Alt+Enter"] {
      screen.stroke(Stroke::on(key, false));
    }
    screen.stroke(Stroke::on("Ctrl+Enter", true));
  });
  assert_eq!(heard, []);
  let heard = stage.hears(|screen| screen.key("Enter"));
  assert_eq!(heard, [Does::Closes(Closes::AndEnds)]);
  let heard = stage.hears(|screen| screen.click("terminal-keep-open"));
  assert_eq!(heard, [Does::Closes(Closes::Keep)]);
  stage.change(|terminal| terminal.closing = None);
  assert_eq!(stage.screen.focus().as_deref(), Some("terminal-screen"));
  assert!(asks(Runs::Unknown).screen.shows("Something may still be running."));
}

#[test]
fn strips_say_why_and_what_can_be_done() {
  let who = Who {
    agent: "Codex".into(),
    helper_of: None,
    helper: None,
    script: None,
  };
  let works = || Shell::Works(Runs::Nothing);
  let all = [
    (
      works(),
      Types::Agent(who),
      "Codex is typing here Take over",
      Does::TakeOver,
    ),
    (
      works(),
      Types::OnlyThePerson,
      "Agents can’t type here Give back",
      Does::GiveBack,
    ),
    (
      Shell::Ended(Some(1)),
      Types::OnlyThePerson,
      "The shell has ended with code 1 Start again",
      Does::StartAgain,
    ),
    (
      Shell::Ended(None),
      Types::All,
      "The shell has ended Start again",
      Does::StartAgain,
    ),
    (
      Shell::NotStarted(Told::said("No such file")),
      Types::All,
      "The shell did not start No such file Try again",
      Does::StartAgain,
    ),
    (
      Shell::FolderGone,
      Types::All,
      r"The folder is gone E:\code\ferry-times Try again",
      Does::StartAgain,
    ),
  ];
  let mut stage = Stage::new(recorded("one"));
  for (shell, types, says, does) in all {
    let hears_keys = matches!(shell, Shell::Works(_));
    stage.change(|terminal| (terminal.shell, terminal.types) = (shell, types));
    let said = stage
      .screen
      .text("terminal-strip")
      .split_whitespace()
      .collect::<Vec<_>>()
      .join(" ");
    assert!(said.ends_with(says), "{said}");
    assert_eq!(stage.hears(|screen| screen.click("terminal-strip-button")), [does]);
    assert_eq!(!stage.hears(|screen| screen.key("x")).is_empty(), hears_keys);
  }
  stage.change(|terminal| (terminal.shell, terminal.types) = (works(), Types::All));
  assert!(!stage.screen.is_there("terminal-strip"));
}

#[test]
fn a_task_of_the_terminal_can_come_back() {
  let pressed = Arc::new(Mutex::new(0));
  let on_press: Arc<dyn Fn() + Send + Sync> = {
    let pressed = pressed.clone();
    Arc::new(move || *pressed.lock().unwrap() += 1)
  };
  let mut screen = Screen::of((WIDE, 100), move |_| {
    AboveTask {
      on_press: on_press.clone(),
    }
    .into()
  });
  assert!(screen.shows("You") && screen.shows("can’t type here"));
  screen.click("terminal-of-task-button");
  assert_eq!(*pressed.lock().unwrap(), 1);
}

#[test]
fn a_long_history_draws_no_more_than_a_short_one() {
  let rows = |many: usize| {
    let without_cursor = |printed: &str| Recorded::new(printed, None, Modes::default());
    let mut stage = Stage::new(without_cursor(&lines(many)));
    let kept = stage.kept.clone();
    let size = stage.size.get_untracked();
    let renders = stage.screen.renders(|screen| {
      let changed = lines(many).replace(&format!("line {}", many - 1), "another");
      without_cursor(&changed).play(&kept, 1, size);
      screen.settle();
    });
    let of_rows = renders.into_iter().filter(|(name, _)| name.contains("Terminal"));
    (of_rows.collect::<Vec<_>>(), stage.screen.painted().len())
  };
  let (few, many) = (rows(18), rows(5000));
  assert_eq!(few, many);
  assert_eq!(few.0.iter().map(|(_, times)| times).sum::<usize>(), 1, "{few:?}");
}

#[test]
fn letters_stand_in_their_cells() {
  let mut stage = Stage::new(recorded(
    "港の時 한국어 🚢 x\n\x1b[41;97mred\x1b[0m \x1b[7mback\x1b[0m\n\x1b[1mbold\x1b[0m \x1b[4munder\x1b[0m ┌──┐",
  ));
  let grounds: Vec<(f32, f32)> = stage
    .screen
    .painted()
    .iter()
    .filter(|quad| quad.height == LINE && quad.y == TOP + LINE)
    .map(|quad| (((quad.x - LEFT) / CELL).round(), (quad.width / CELL).round()))
    .collect();
  assert_eq!(grounds[..2], [(0.0, 3.0), (4.0, 4.0)]);
  stage.screen.picture("terminal-letters");
}

#[test]
fn the_cursor_has_the_shape_that_the_program_wants() {
  for (shape, width, height) in [
    (Shape::Block, CELL, 15.0),
    (Shape::Line, CELL, 2.0),
    (Shape::Bar, 2.0, 15.0),
  ] {
    let cursor = Cursor {
      row: 1,
      column: 2,
      shape,
      blinks: false,
    };
    let mut stage = Stage::new(Recorded::new("one\ntwo", Some(cursor), Modes::default()));
    let drawn = stage.screen.bounds("terminal-cursor");
    assert!((drawn.x - LEFT - 2.0 * CELL).abs() < 0.1, "{shape:?}: {drawn:?}");
    assert!((drawn.width - width).abs() < 0.1, "{shape:?}: {drawn:?}");
    assert_eq!(drawn.height, height, "{shape:?}");
  }
}
