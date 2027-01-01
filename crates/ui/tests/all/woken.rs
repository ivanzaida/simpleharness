use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use lurq::layout::quad::{Quad, QuadContent};
use lurq::node::Element;
use lurq::node::color::Color;
use lurq::node::dimension::Dimension;
use simpleharness_link::settings::Theme;
use simpleharness_ui::explained::Explained;
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::step::Opens;
use simpleharness_ui::theme::{Shade, Type};
use simpleharness_ui::woken::{Became, Happened, Press, Subject, Tells, Untold, Why, Woken};

use crate::support::Screen;

const CLAUDE: &str = "Claude Code";
const TESTS: &str = "cargo test --workspace";
const ORDINARY: &str = "cargo fmt --check && cargo clippy --all-targets --all-features -- -D warnings";
const NOT_TOLD: &str = "Claude Code hasn’t been told.";
const LIMIT: &str = "The account Work is at its limit until 16:00.";
const WIDTH: u32 = 720;
const REST: Duration = Duration::from_millis(600);

fn failed() -> Happened {
  Happened::Ended {
    result: Some("1 failed".to_owned()),
    has_failed: true,
    after: 252_000,
  }
}

fn stopped() -> Why {
  Why::NotTold {
    why: None,
    other_account: None,
  }
}

fn at_limit() -> Why {
  Why::NotTold {
    why: Some(LIMIT.into()),
    other_account: Some("Personal".into()),
  }
}

#[derive(Clone)]
struct Shown {
  command: &'static str,
  happened: Happened,
  why: Signal<Option<Why>>,
  tells: Tells,
  pressed: Arc<Mutex<Vec<Press>>>,
}

impl Shown {
  fn of(command: &'static str, happened: Happened, why: Option<Why>) -> Self {
    Self {
      command,
      happened,
      why: Signal::new(why),
      tells: Tells::AtAPress,
      pressed: Arc::default(),
    }
  }

  fn screen(&self, width: u32) -> Screen {
    let (own, button, pressed) = (self.clone(), ElementRef::new(), self.pressed.clone());
    let on_press: Arc<dyn Fn(Press) + Send + Sync> = Arc::new(move |press| pressed.lock().unwrap().push(press));
    let mut screen = Screen::of((width, 300), move |_| {
      let untold = own.why.get().map(|why| Untold {
        agent: CLAUDE.to_owned(),
        why,
        tells: own.tells,
        button: button.clone(),
      });
      let woken = Woken {
        id: "woken".into(),
        of: Subject::Command(own.command.into()),
        happened: own.happened.clone(),
        opens: Opens::Pane { is_open: false },
        untold,
        on_press: on_press.clone(),
      };
      Column::new()
        .id("all")
        .width(Dimension::Pct(100.0))
        .child(Element::from(woken))
        .into()
    });
    screen.settle();
    screen
  }

  fn taken(&self) -> Vec<Press> {
    std::mem::take(&mut self.pressed.lock().unwrap())
  }
}

fn colour_of(screen: &Screen, says: &str) -> Option<Color> {
  screen.painted().into_iter().find_map(|quad| match quad.content {
    QuadContent::Text { text, style, .. } if text.contains(says) => Some(style.color),
    _ => None,
  })
}

struct Drawn {
  command: String,
  note: String,
  left: f32,
  wide: f32,
  needs: f32,
}

fn drawn(screen: &mut Screen) -> Drawn {
  let line = screen.bounds("woken-line");
  let is_in_line = |quad: &Quad| {
    let middle = quad.y + quad.height / 2.0;
    (line.y..line.y + line.height).contains(&middle) && quad.x < line.x + line.width
  };
  let quads = screen.painted().into_iter().filter(is_in_line);
  let is_symbol = |text: &str| text.starts_with(|char| ('\u{e000}'..='\u{f8ff}').contains(&char));
  let texts = quads.filter_map(|quad| match quad.content {
    QuadContent::Text { text, .. } if !is_symbol(&text) => Some((quad.x, quad.width, text)),
    _ => None,
  });
  let mut texts: Vec<_> = texts.collect();
  texts.sort_by(|(one, ..), (other, ..)| one.total_cmp(other));
  let (_, _, command) = texts.remove(0);
  let note: String = texts.iter().map(|(_, _, text)| text.as_str()).collect();
  let ends = texts.iter().map(|(x, wide, _)| x + wide).fold(0.0, f32::max);
  let label = Type::Label.style();
  let measured = texts
    .iter()
    .map(|(_, _, text)| screen.app().measure_text(text, &label).width);
  let needs = measured.sum();
  let left = texts[0].0;
  Drawn {
    command,
    left,
    wide: ends - left,
    note,
    needs,
  }
}

#[test]
fn woken_line_says_how_a_command_has_ended_or_what_it_has_printed() {
  let ended = |result: Option<&str>, has_failed| Happened::Ended {
    result: result.map(str::to_owned),
    has_failed,
    after: 362_000,
  };
  let printed = |line: &str, more| Happened::Printed {
    line: line.to_owned(),
    more,
  };
  for (happened, says) in [
    (failed(), "has ended · 1 failed · 4 min 12 s"),
    (ended(Some("62 passed"), false), "has ended · 62 passed · 6 min 2 s"),
    (ended(None, false), "has ended · 6 min 2 s"),
    (
      printed("Listening on http://localhost:8080", 0),
      "has printed “Listening on http://localhost:8080”",
    ),
    (printed("error 1", 1), "has printed “error 1” and 1 more line"),
    (
      printed("error 1\nb", 1200),
      "has printed “error 1 b” and 1,200 more lines",
    ),
  ] {
    let mut screen = Shown::of(TESTS, happened, None).screen(WIDTH);
    assert_eq!(screen.label("woken-line"), format!("{TESTS} {says}"));
    let drawn = drawn(&mut screen);
    assert_eq!((&*drawn.command, &*drawn.note), (TESTS, says));
  }
  let mut screen = Shown::of(TESTS, failed(), None).screen(WIDTH);
  let line = screen.bounds("woken-line");
  assert_eq!((line.x, line.height), (0.0, 20.0));
  assert!(line.width < 480.0, "it is only as wide as what it says: {}", line.width);
  let attention = Shade::Attention.value(Theme::Dark);
  assert_eq!(colour_of(&screen, "1 failed"), Some(attention));
  screen.click("woken-line");
}

#[test]
fn woken_line_says_what_became_of_a_helper() {
  let done = || Became::Done { after: 252_000 };
  let why = || Became::Stopped {
    why: "Codex is at its limit until 16:00".into(),
  };
  for (how, commits, not_committed, says) in [
    (done(), 2, 0, "is done · 2 commits · 4 min 12 s"),
    (done(), 0, 0, "is done · 4 min 12 s"),
    (done(), 0, 3, "is done · 3 files not committed · 4 min 12 s"),
    (
      why(),
      1,
      0,
      "has stopped · Codex is at its limit until 16:00 · 1 commit",
    ),
    (Became::StoppedByYou, 0, 0, "was stopped by you"),
    (Became::StoppedWithTheTurn, 0, 0, "was stopped with the turn"),
    (Became::CutOff, 0, 0, "was cut off"),
  ] {
    let happened = Happened::HelperEnded {
      how: how.clone(),
      commits,
      not_committed,
    };
    let mut screen = of_a_helper("last-row", happened, WIDTH);
    assert_eq!(screen.label("woken-line"), format!("last-row {says}"));
  }
  let happened = Happened::HelperEnded {
    how: why(),
    commits: 1,
    not_committed: 0,
  };
  let long: &'static str = Box::leak("every departure ".repeat(40).into_boxed_str());
  let mut screen = of_a_helper(long, happened.clone(), 320);
  assert_eq!(screen.sticks_out_of("woken-line"), Vec::<String>::new());
  let screen = of_a_helper("importer", happened, WIDTH);
  let shown = colour_of(&screen, "at its limit");
  assert_eq!(
    shown,
    Some(Shade::Attention.value(Theme::Dark)),
    "it is not only orange, it says so"
  );
}

fn of_a_helper(name: &'static str, happened: Happened, width: u32) -> Screen {
  let mut screen = Screen::of((width, 300), move |_| {
    let woken = Woken {
      id: "woken".into(),
      of: Subject::Helper {
        name: name.into(),
        agent: "Codex".into(),
      },
      happened: happened.clone(),
      opens: Opens::Pane { is_open: false },
      untold: None,
      on_press: Arc::new(|_| {}),
    };
    Column::new()
      .id("all")
      .width(Dimension::Pct(100.0))
      .child(Element::from(woken))
      .into()
  });
  screen.settle();
  screen
}

#[test]
fn woken_line_cuts_the_command_and_not_what_has_become_of_it() {
  let long: &'static str = Box::leak(format!("cargo run -- {}", "week ".repeat(400)).into_boxed_str());
  for (command, width) in [
    (ORDINARY, WIDTH),
    (ORDINARY, 448),
    (TESTS, 320),
    (long, WIDTH),
    (long, 320),
  ] {
    let mut screen = Shown::of(command, failed(), Some(stopped())).screen(width);
    let line = screen.bounds("woken-line");
    assert!(line.width <= width as f32, "{line:?}");
    let drawn = drawn(&mut screen);
    let begin = drawn.command.trim_end_matches('…');
    assert!(
      begin != drawn.command && command.starts_with(begin),
      "{}",
      drawn.command
    );
    assert_eq!(drawn.note, "has ended · 1 failed · 4 min 12 s");
    assert!(
      (drawn.wide - drawn.needs).abs() < 1.0,
      "{} of {}",
      drawn.wide,
      drawn.needs
    );
    assert_eq!(screen.sticks_out_of("woken-line"), Vec::<String>::new());
    let tell = screen.bounds("woken-tell");
    assert!(tell.y >= line.y + line.height, "there is no room beside it");
  }
}

#[test]
fn woken_line_cuts_what_was_printed_and_not_the_words_around_it() {
  let printed = |more| Happened::Printed {
    line: "error[E0308]: mismatched types: expected `&mut Ctx`, found `&Ctx` in crates/ui/src/step.rs".to_owned(),
    more,
  };
  let (one, many) = ((0, "…”"), (1200, "…” and 1,200 more lines"));
  for (command, (more, end), width) in [
    ("cargo run -- serve", many, WIDTH),
    ("cargo run -- serve", one, 448),
    (ORDINARY, many, WIDTH),
    (ORDINARY, many, 448),
  ] {
    let mut screen = Shown::of(command, printed(more), None).screen(width);
    let drawn = drawn(&mut screen);
    assert_eq!(drawn.command.contains('…'), command == ORDINARY, "{}", drawn.command);
    assert!(
      (drawn.wide - drawn.needs).abs() < 1.0,
      "{} of {}",
      drawn.wide,
      drawn.needs
    );
    assert!(drawn.note.starts_with("has printed “error"), "{}", drawn.note);
    assert!(drawn.note.ends_with(end), "{}", drawn.note);
    assert_eq!(screen.sticks_out_of("woken-line"), Vec::<String>::new());
    let line = screen.bounds("woken-line");
    screen.hover_at(drawn.left + 2.0, line.center().1);
    screen.wait(REST);
    let end = end.trim_start_matches('…');
    assert!(screen.shows(&format!("in crates/ui/src/step.rs{end}")));
  }
}

#[test]
fn woken_line_without_any_room_ends_in_dots() {
  let mut screen = Shown::of(ORDINARY, failed(), None).screen(260);
  let drawn = drawn(&mut screen);
  assert!(
    drawn.note.starts_with("has ended · 1 failed") && drawn.note.ends_with('…'),
    "{}",
    drawn.note
  );
  assert_eq!(screen.sticks_out_of("woken-line"), Vec::<String>::new());
}

#[test]
fn woken_agent_that_has_not_been_told_is_told_at_a_press() {
  let shown = Shown::of(TESTS, failed(), Some(stopped()));
  let mut screen = shown.screen(WIDTH);
  assert!(screen.shows(NOT_TOLD));
  let (line, tell) = (screen.bounds("woken-line"), screen.bounds("woken-tell"));
  assert_eq!(line.center().1, tell.center().1, "it stands beside the line");
  screen.wait(DOUBLE);
  screen.click("woken-tell");
  assert_eq!(shown.taken(), [Press::Tells]);
  screen.click("woken-line");
  assert_eq!(shown.taken(), [Press::Opens]);

  screen.resize(420, 300);
  screen.settle();
  let (line, tell) = (screen.bounds("woken-line"), screen.bounds("woken-tell"));
  assert!(tell.y >= line.y + line.height, "it goes below where there is no room");

  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("woken-tell"));
  screen.wait(DOUBLE);
  screen.key("Enter");
  assert_eq!(shown.taken(), [Press::Tells]);
  shown.why.set(None);
  screen.settle();
  assert!(!screen.is_there("woken-tell") && screen.is_there("woken-line"));
}

#[test]
fn woken_agent_at_a_limit_is_told_with_another_account_below_the_line() {
  let shown = Shown::of(TESTS, failed(), Some(at_limit()));
  let mut screen = shown.screen(WIDTH);
  let (line, tell) = (screen.bounds("woken-line"), screen.bounds("woken-tell"));
  assert_eq!(
    (tell.y, tell.height),
    (line.y + line.height, 28.0),
    "also where there is room beside it"
  );
  assert!(screen.shows(NOT_TOLD) && screen.shows(LIMIT));
  assert_eq!(screen.label("woken-tell"), "Tell it with Personal");
  assert_eq!(colour_of(&screen, LIMIT), Some(Shade::Attention.value(Theme::Dark)));

  let shown = Shown::of(TESTS, failed(), Some(Why::WentOnAlone { times: 20 }));
  let mut screen = shown.screen(WIDTH);
  assert!(screen.shows("Claude Code went on 20 times without a word from you and stopped here."));
  let (line, tell) = (screen.bounds("woken-line"), screen.bounds("woken-tell"));
  assert_eq!(tell.y, line.y + line.height + 8.0);
  assert_eq!(screen.label("woken-tell"), "Go on");
  screen.hover("woken-tell");
  screen.wait(REST);
  assert!(screen.shows("Tell Claude Code, and let it go on up to 20 more times"));
}

#[test]
fn woken_agent_is_not_told_twice_or_without_a_runner() {
  let shown = Shown::of(TESTS, failed(), Some(Why::WentOnAlone { times: 20 }));
  let mut narrow = shown.screen(300);
  assert_eq!(narrow.sticks_out_of("all"), Vec::<String>::new());
  for tells in [Tells::Already, Tells::NotNow] {
    let shown = Shown {
      tells,
      ..Shown::of(TESTS, failed(), Some(stopped()))
    };
    let mut screen = shown.screen(WIDTH);
    screen.click("woken-tell");
    assert_eq!(shown.taken(), [], "{tells:?}");
  }
}

fn of(subject: Subject, happened: Happened, why: Option<Why>, width: u32) -> (Screen, Arc<Mutex<Vec<Press>>>) {
  let (button, pressed) = (ElementRef::new(), Arc::<Mutex<Vec<Press>>>::default());
  let presses = pressed.clone();
  let on_press: Arc<dyn Fn(Press) + Send + Sync> = Arc::new(move |press| presses.lock().unwrap().push(press));
  let mut screen = Screen::of((width, 500), move |_| {
    let untold = why.clone().map(|why| Untold {
      agent: CLAUDE.to_owned(),
      why,
      tells: Tells::AtAPress,
      button: button.clone(),
    });
    let woken = Woken {
      id: "woken".into(),
      of: subject.clone(),
      happened: happened.clone(),
      opens: Opens::Pane { is_open: false },
      untold,
      on_press: on_press.clone(),
    };
    Column::new()
      .id("all")
      .width(Dimension::Pct(100.0))
      .child(Element::from(woken))
      .into()
  });
  screen.settle();
  (screen, pressed)
}

#[test]
fn woken_line_says_the_words_of_an_agent_and_has_the_command_under_the_pointer() {
  let said = |says: &str| {
    Subject::Said(Explained {
      command: TESTS.to_owned(),
      agent: CLAUDE.to_owned(),
      says: says.to_owned(),
    })
  };
  let note = "has ended · 1 failed · 4 min 12 s";
  let (mut screen, pressed) = of(said(" Checks\u{202e} the\n\tworkspace "), failed(), None, WIDTH);
  let says = r"Checks\u{202E} the workspace";
  assert_eq!(screen.label("woken-line"), format!("{says} {note}"));
  assert_eq!(drawn(&mut screen).command, says);
  assert!(!screen.shows(TESTS));
  screen.click("woken-says");
  assert_eq!(*pressed.lock().unwrap(), [Press::Opens]);
  screen.leave();
  screen.hover("woken-says");
  screen.wait(REST);
  assert!(screen.shows(TESTS) && screen.shows(&format!("{CLAUDE}: {says}")));

  let long = "Checks the whole workspace for warnings and all that the import needs";
  let (mut screen, _) = of(said(long), failed(), None, 320);
  let drawn = drawn(&mut screen);
  assert!(drawn.command.ends_with('…'), "{}", drawn.command);
  assert_eq!(drawn.note, note);
  assert_eq!(screen.sticks_out_of("woken-line"), Vec::<String>::new());
}

#[test]
fn woken_line_says_that_a_file_can_be_changed_again() {
  let file = || Subject::File("src/feed.rs".into());
  let (mut free, _) = of(file(), Happened::IsFree, None, WIDTH);
  let (mut released, _) = of(file(), Happened::Released, None, WIDTH);
  assert!(free.label("woken-line").starts_with("src/feed.rs "));
  assert!(released.label("woken-line").contains("released"));
  assert_ne!(free.label("woken-line"), released.label("woken-line"));
}
