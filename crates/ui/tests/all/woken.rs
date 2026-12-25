use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use lurq::layout::quad::{Quad, QuadContent};
use lurq::node::Element;
use lurq::node::color::Color;
use lurq::node::dimension::Dimension;
use simpleharness_link::settings::Theme;
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::step::Opens;
use simpleharness_ui::theme::Shade;
use simpleharness_ui::woken::{Happened, Press, Tells, Untold, Why, Woken};

use crate::support::Screen;

const CLAUDE: &str = "Claude Code";
const TESTS: &str = "cargo test --workspace";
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
        command: own.command.into(),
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

fn says(quad: &Quad) -> String {
  match &quad.content {
    QuadContent::Text { text, .. } => text.clone(),
    QuadContent::RichText { spans, .. } => spans.iter().map(|span| &*span.text).collect(),
    _ => String::new(),
  }
}

fn colour_of(screen: &Screen, says: &str) -> Option<Color> {
  screen.painted().into_iter().find_map(|quad| match quad.content {
    QuadContent::Text { text, style, .. } if text.contains(says) => Some(style.color),
    QuadContent::RichText { spans, .. } => {
      let own = spans.iter().find(|span| span.text.contains(says));
      own.map(|span| span.style.color)
    }
    _ => None,
  })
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
    assert!(screen.shows(TESTS) && screen.shows(says), "{says}");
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
fn woken_line_with_a_very_long_command_keeps_what_has_happened() {
  let long: &'static str = Box::leak(format!("cargo run -- {}", "week ".repeat(400)).into_boxed_str());
  for width in [WIDTH, 320] {
    let shown = Shown::of(long, failed(), Some(stopped()));
    let mut screen = shown.screen(width);
    let line = screen.bounds("woken-line");
    let note = screen
      .painted()
      .into_iter()
      .find(|quad| says(quad).contains("has ended"))
      .unwrap();
    assert!(line.width <= width as f32, "{line:?}");
    assert!(note.x + note.width <= line.x + line.width, "{} in {line:?}", note.x);
    assert_eq!(says(&note), "has ended · 1 failed · 4 min 12 s", "nothing of it is cut");
    let tell = screen.bounds("woken-tell");
    assert!(tell.y >= line.y + line.height, "there is no room beside it");
    assert_eq!(screen.sticks_out_of("woken-line"), Vec::<String>::new());
  }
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
