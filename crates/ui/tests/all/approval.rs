use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::app::events::MouseButton;
use lurq::app::events::MouseEvent;
use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use lurq::layout::quad::{Quad, QuadContent};
use simpleharness_link::approval::Typed;
use simpleharness_link::changes::Lines;
use simpleharness_ui::approval::{About, Approval, Listed, Offer, OnPress, Press, Want, When};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::explained::Explained;
use simpleharness_ui::screen::written_with_ctrl;

use crate::controls::Paper;
use crate::support::Screen;

const HALF_A_SECOND: Duration = Duration::from_millis(500);

fn code(verb: &str, code: impl Into<String>) -> Want {
  want(verb, About::Code(code.into()))
}

fn edit(name: &str) -> Want {
  want("Edit", About::Link(name.to_owned()))
}

fn want(verb: &str, about: About) -> Want {
  Want {
    verb: verb.to_owned(),
    about,
    explained: None,
    beside: Vec::new(),
    below: None,
    lines: None,
    left_out_bytes: None,
  }
}

trait Beside {
  fn beside(self, says: &str) -> Self;
}

impl Beside for Want {
  fn beside(mut self, says: &str) -> Self {
    self.beside.push(says.to_owned());
    self
  }
}

fn offer(says: &str) -> Offer {
  Offer {
    says: says.to_owned(),
    detail: None,
    note: None,
  }
}

#[derive(Clone, Default)]
struct Pressed(Arc<Mutex<Vec<(u64, Press)>>>);

impl Pressed {
  fn take(&self) -> Vec<(u64, Press)> {
    std::mem::take(&mut self.0.lock().unwrap())
  }
}

struct Shown {
  screen: Screen,
  asks: Signal<Approval>,
  is_there: Signal<bool>,
  pressed: Pressed,
  lost: Arc<Mutex<Vec<u64>>>,
}

impl Shown {
  fn change(&mut self, change: impl FnOnce(&mut Approval)) {
    self.asks.update(change);
    self.screen.settle();
  }

  fn comes(&mut self, number: u64, wants: impl Into<Arc<[Want]>>) {
    self.change(|asks| (asks.number, asks.wants) = (number, wants.into()));
  }

  fn is_seen(&mut self) {
    self.screen.wait(HALF_A_SECOND);
  }

  #[track_caller]
  fn takes(&mut self, does: impl FnOnce(&mut Screen), expected: &[(u64, Press)]) {
    self.pressed.take();
    does(&mut self.screen);
    self.screen.settle();
    assert_eq!(self.pressed.take(), expected);
  }

  fn rest(&self) -> Option<String> {
    let is_there = self.screen.is_there("asks-rest");
    is_there.then(|| self.screen.text("asks-rest"))
  }
}

fn row(size: (u32, u32), wants: impl Into<Arc<[Want]>>) -> Shown {
  row_below(0.0, size, wants)
}

fn row_below(above: f32, size: (u32, u32), wants: impl Into<Arc<[Want]>>) -> Shown {
  let (pressed, lost) = (Pressed::default(), Arc::<Mutex<Vec<u64>>>::default());
  let on_press = {
    let pressed = pressed.clone();
    Arc::new(move |number, press, _: Option<&ElementRef>| pressed.0.lock().unwrap().push((number, press)))
  };
  let asks = Signal::new(Approval {
    permissions: None,
    instead_of_once: None,
    id: "asks".into(),
    number: 1,
    agent: "Codex".to_owned(),
    asked_by: None,
    waiting_behind: 0,
    wants: wants.into(),
    offers: [offer("Allow this command in this chat")].into(),
    can_be_allowed: When::Now,
    can_be_answered: true,
    answering: None,
    refused: None,
    on_press,
    on_lost_focus: {
      let lost = lost.clone();
      Arc::new(move |number| lost.lock().unwrap().push(number))
    },
  });
  let is_there = Signal::new(true);
  let (shown, shows) = (asks.clone(), is_there.clone());
  let screen = Screen::of(size, move |_| {
    Column::new()
      .padding_top(above)
      .with_children(shows.get().then(|| shown.get()))
      .child(quiet("Other").id("other").on_click(|_| {}))
      .into()
  });
  Shown {
    screen,
    asks,
    is_there,
    pressed,
    lost,
  }
}

const CHECKS: &str = "cargo fmt --check\n&& cargo clippy --all-targets --all-features -- -D warnings\n\
                      && cargo test --workspace";

const LINE: f32 = 18.0;

fn said_by(quad: &Quad) -> Option<String> {
  match &quad.content {
    QuadContent::Text { text, .. } => Some(text.to_string()),
    QuadContent::RichText { spans, .. } => Some(spans.iter().map(|span| &*span.text).collect()),
    _ => None,
  }
}

fn numbered(lines: usize) -> String {
  (1..=lines).map(|at| format!("echo {at}\n")).collect()
}

fn twelve_lines() -> String {
  let mut command = "cargo fmt --check\n&& cargo clippy --all-targets --all-features -- -D warnings\n".to_owned();
  for at in 1..=9 {
    command.push_str(&format!("&& cargo test --test case_{at}\n"));
  }
  command + "&& cargo test --workspace"
}

#[test]
fn approval_stands_as_drawn() {
  for (command, high) in [
    ("cargo test --test csv_rows", 44.0),
    (CHECKS, 80.0),
    (&*numbered(6), 116.0),
  ] {
    let mut shown = row((760, 900), [code("Run", command)]);
    assert_eq!(shown.screen.bounds("asks").height, high, "{command}");
    for (part, left, width) in [("deny", 619.0, 49.0), ("allow", 676.0, 51.0), ("offers", 728.0, 24.0)] {
      let bounds = shown.screen.bounds(&format!("asks-{part}"));
      assert!((bounds.x - left).abs() < 2.0, "{part}: {bounds:?}");
      assert!((bounds.width - width).abs() < 2.0, "{part}: {bounds:?}");
      assert_eq!((bounds.y, bounds.height), (8.0, 28.0), "{part}");
    }
    assert_eq!(shown.rest(), None);
  }
}

#[test]
fn approval_folds_a_long_command_to_its_first_two_and_last_lines() {
  let mut shown = row((720, 480), [code("Run", twelve_lines())]);
  assert_eq!(shown.screen.bounds("asks").height, 116.0);
  assert_eq!(shown.rest(), None);
  assert_eq!(shown.screen.label("asks-more-0"), "Show 9 more lines");
  assert_eq!(shown.screen.said("asks-more-0", "a11y_role").as_deref(), Some("button"));
  assert!(!shown.screen.shows("case_1"));
  for part in ["asks-more-0", "asks-deny", "asks-allow", "asks-offers"] {
    assert!(shown.screen.in_view(part), "{part}");
  }
  let first = "cargo fmt --check\n&& cargo clippy --all-targets --all-features -- -D warnings";
  let last = "&& cargo test --workspace";
  shown.screen.picture("approval-long-command-folded");
  let body = shown.screen.bounds("asks-body");
  let quads = shown.screen.painted();
  let seen = |says: &str| {
    quads.iter().any(|quad| {
      let clip = &quad.clip;
      said_by(quad).as_deref() == Some(says)
        && quad.y >= body.y - 0.5
        && quad.y + quad.height <= body.y + body.height + 0.5
        && (!clip.active || (clip.y <= quad.y + 0.5 && clip.y + clip.height >= quad.y + quad.height - 0.5))
    })
  };
  assert!(seen(first), "the first two lines are seen");
  assert!(seen(last), "the last line is seen without scrolling");
  let top = |says: &str| {
    quads
      .iter()
      .find(|quad| said_by(quad).as_deref() == Some(says))
      .map(|quad| quad.y)
      .unwrap()
  };
  assert!(top(first) < top("Show 9 more lines"));
  assert!(top("Show 9 more lines") < top(last));
}

#[test]
fn approval_opens_and_folds_the_lines_between_a_long_command() {
  let mut shown = row((720, 480), [code("Run", twelve_lines())]);
  shown.screen.click("asks-more-0");
  shown.screen.settle();
  assert_eq!(shown.screen.label("asks-more-0"), "Show less");
  for at in 1..=9 {
    assert!(shown.screen.shows(&format!("&& cargo test --test case_{at}")), "{at}");
  }
  assert_eq!(shown.screen.bounds("asks").height, 240.0);
  for part in ["asks-deny", "asks-allow", "asks-offers"] {
    assert!(shown.screen.in_view(part), "{part}");
  }
  shown.screen.scroll("asks-body", 1000.0);
  shown.screen.settle();
  assert!(shown.screen.in_view("asks-more-0"), "Show less stands at the end");
  assert!(shown.screen.in_view("asks-deny"));
  assert!(shown.screen.in_view("asks-allow"));
  shown.screen.click("asks-more-0");
  shown.screen.settle();
  assert_eq!(shown.screen.bounds("asks").height, 116.0);
  assert_eq!(shown.screen.label("asks-more-0"), "Show 9 more lines");
  assert_eq!(shown.rest(), None);
  assert!(!shown.screen.shows("case_1"));
  for part in ["asks-more-0", "asks-deny", "asks-allow", "asks-offers"] {
    assert!(shown.screen.in_view(part), "{part}");
  }
}

#[test]
fn approval_says_when_one_middle_line_is_hidden() {
  let mut shown = row((760, 900), [code("Run", "alpha\nbeta\ngamma\ndelta")]);
  assert_eq!(shown.screen.bounds("asks").height, 116.0);
  assert_eq!(shown.screen.label("asks-more-0"), "Show 1 more line");
  assert!(shown.screen.shows("alpha\nbeta"));
  assert!(!shown.screen.shows("gamma"));
  assert!(shown.screen.shows("delta"));
  shown.screen.click("asks-more-0");
  shown.screen.settle();
  assert!(shown.screen.shows("gamma"));
  assert_eq!(shown.screen.label("asks-more-0"), "Show less");
}

#[test]
fn approval_folds_only_long_commands() {
  for (command, high) in [
    ("cargo test --test csv_rows", 44.0),
    ("echo one\necho two", 62.0),
    (CHECKS, 80.0),
  ] {
    let mut shown = row((760, 900), [code("Run", command)]);
    assert_eq!(shown.screen.bounds("asks").height, high, "{command}");
    assert!(!shown.screen.is_there("asks-more-0"), "{command}");
    assert!(shown.screen.shows(command), "{command}");
    assert_eq!(shown.rest(), None, "{command}");
  }
  let long = "alpha\nbeta\ngamma\ndelta\nomega";
  for ask in [
    want("Type", About::Typed(format!("{long}\n"))),
    want("Say", About::Words(long.to_owned())),
    sends([listed("body", long)]),
    goes_on("Go on with", long, None),
  ] {
    let mut shown = row((760, 900), [ask.clone()]);
    assert!(!shown.screen.is_there("asks-more-0"), "{ask:?}");
    assert!(shown.screen.shows("omega"), "{ask:?}");
    assert_eq!(shown.rest(), None, "{ask:?}");
  }
}

#[test]
fn approval_folds_a_long_command_with_the_keyboard() {
  let mut shown = row((720, 480), [code("Run", twelve_lines())]);
  shown.screen.key("Tab");
  assert_eq!(shown.screen.focus().as_deref(), Some("asks-more-0"));
  assert_eq!(shown.screen.label("asks-more-0"), "Show 9 more lines");
  assert_eq!(shown.screen.said("asks-more-0", "a11y_role").as_deref(), Some("button"));
  shown.takes(|screen| screen.key("Enter"), &[]);
  assert!(shown.screen.shows("case_1"));
  assert_eq!(shown.screen.focus().as_deref(), Some("asks-more-0"));
  assert_eq!(shown.screen.label("asks-more-0"), "Show less");
  shown.takes(|screen| screen.key("Enter"), &[]);
  assert!(!shown.screen.shows("case_1"));
  assert_eq!(shown.screen.focus().as_deref(), Some("asks-more-0"));
  assert_eq!(shown.screen.label("asks-more-0"), "Show 9 more lines");
  shown.takes(|screen| screen.key("Tab"), &[]);
  assert_eq!(shown.screen.focus().as_deref(), Some("asks-deny"));
  shown.is_seen();
  shown.takes(|screen| screen.key("Ctrl+Enter"), &[(1, Press::Allow)]);
}

#[test]
fn approval_folds_a_very_large_command_without_laying_out_its_lines() {
  let mut shown = row((760, 900), [code("Run", "x\n".repeat(2_000_000))]);
  assert_eq!(shown.screen.bounds("asks").height, 116.0);
  assert_eq!(shown.screen.label("asks-more-0"), "Show 1,999,997 more lines");
  assert_eq!(shown.screen.text("asks-body").matches('x').count(), 3);
  assert_eq!(shown.rest(), None);
}

#[test]
fn approval_says_who_asks_and_what_for() {
  let several = [
    code("Run", "git pull").beside("in E:\\code\\other"),
    Want {
      lines: Some(Lines {
        added: 412,
        removed: 96,
      }),
      ..edit("csv.rs")
    },
    want("Search the web for", About::Words("ferry times".to_owned())),
  ];
  let mut shown = row((760, 900), several);
  let says = shown.screen.text("asks-body");
  assert_eq!(
    says,
    "Run git pull in E:\\code\\other Edit csv.rs +412 −96 Search the web for ferry times"
  );
  assert_eq!(shown.screen.label("asks"), "Codex asks you to allow this");
  shown.change(|asks| {
    asks.agent = "DeepSeek".to_owned();
    asks.asked_by = Some("routes · DeepSeek".to_owned());
  });
  assert!(
    shown
      .screen
      .text("asks-body")
      .starts_with("routes · DeepSeek Run git pull")
  );
  assert_eq!(shown.screen.label("asks"), "routes · DeepSeek asks you to allow this");
}

#[test]
fn approval_says_how_many_more_wait() {
  let mut shown = row((760, 300), [code("Run", "cargo bench")]);
  assert!(!shown.screen.is_there("more-wait"));
  for (more, says) in [(1, "1 more waits"), (12, "12 more wait")] {
    shown.change(|asks| asks.waiting_behind = more);
    assert_eq!(shown.screen.text("more-wait"), says);
  }
  let (more, deny) = (shown.screen.bounds("more-wait"), shown.screen.bounds("asks-deny"));
  assert!(more.y >= deny.y + deny.height, "it stands under what is pressed");
  assert_eq!(shown.screen.sticks_out_of("asks"), [""; 0]);
}

#[test]
fn approval_keeps_half_of_a_narrow_card_for_what_is_asked() {
  let mut shown = row((480, 300), [code("Run", "cargo bench")]);
  shown.change(|asks| asks.waiting_behind = 1);
  let (asks, body) = (shown.screen.bounds("asks"), shown.screen.bounds("asks-body"));
  assert!(
    body.width >= asks.width / 2.0,
    "the command has {} of {}",
    body.width,
    asks.width
  );
  assert_eq!(shown.screen.sticks_out_of("asks"), [""; 0]);
}

#[test]
fn approval_says_which_link_was_pressed() {
  let mut shown = row((760, 900), [code("Run", "git pull"), edit("csv.rs"), edit("rows.rs")]);
  // A look at the change allows nothing, so it can come at once, and while the answer is on its way.
  shown.takes(|screen| screen.click("asks-link-1"), &[(1, Press::Link { want: 1 })]);
  shown.change(|asks| asks.answering = Some(Press::Allow));
  shown.takes(|screen| screen.click("asks-link-2"), &[(1, Press::Link { want: 2 })]);
  assert_eq!(shown.screen.said("asks-link-2", "a11y_role").as_deref(), Some("link"));
  shown.takes(|screen| screen.key("Enter"), &[(1, Press::Link { want: 2 })]);
}

#[test]
fn approval_counts_hidden_program_script_lines_at_their_own_height() {
  let hidden = |lines| {
    let program = About::Program {
      name: "Paint".to_owned(),
      by: Some("Microsoft".to_owned()),
      file: None,
      warning: None,
      note: Some("It can start other programs.".to_owned()),
      script: Some(numbered(lines)),
    };
    let mut shown = row((720, 480), [want("Use", program)]);
    let count = |shown: &Shown| {
      shown
        .rest()
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse::<usize>()
        .unwrap()
    };
    let below = count(&shown);
    shown.screen.scroll("asks-body", 100_000.0);
    shown.screen.settle();
    (below, count(&shown))
  };
  let (below, above) = hidden(100);
  assert_eq!(hidden(300), (below + 200, above + 200));
}

#[test]
fn approval_grows_to_half_the_window_and_then_scrolls() {
  let mut shown = row((720, 480), [code("Run", numbered(300))]);
  assert_eq!(shown.screen.bounds("asks").height, 116.0);
  assert_eq!(shown.rest(), None);
  shown.screen.click("asks-more-0");
  shown.screen.settle();
  assert_eq!(shown.screen.bounds("asks").height, 240.0);
  assert_eq!(shown.rest().as_deref(), Some("288 more lines"));
  shown.screen.picture("approval-long");
  shown.screen.scroll("asks-body", 180.0);
  shown.screen.settle();
  assert_eq!(shown.rest().as_deref(), Some("278 more lines"));
  shown.screen.scroll("asks-body", 100_000.0);
  shown.screen.settle();
  assert_eq!(shown.rest().as_deref(), Some("290 lines above"));
  for part in ["asks-deny", "asks-allow", "asks-offers", "asks-rest"] {
    assert!(shown.screen.in_view(part), "{part}");
  }
  shown.screen.resize(720, 800);
  shown.screen.settle();
  assert_eq!(shown.screen.bounds("asks").height, 400.0);
  shown.comes(2, [code("Run", numbered(300))]);
  assert_eq!(shown.screen.bounds("asks").height, 116.0);
  assert_eq!(shown.rest(), None);
  shown.screen.click("asks-more-0");
  shown.screen.settle();
  assert_eq!(shown.screen.bounds("asks").height, 400.0);
  assert_eq!(
    shown.rest().as_deref(),
    Some("279 more lines"),
    "the next one begins at its top"
  );
  shown.comes(3, [code("Run", "ls")]);
  assert_eq!(shown.screen.bounds("asks").height, 44.0);
  assert_eq!(shown.rest(), None);
}

#[test]
fn approval_counts_the_lines_that_are_there() {
  let files = || (0..40).map(|at| edit(&format!("{at}.csv")));
  let mut shown = row((760, 900), files().collect::<Vec<_>>());
  // 434 pixels are left for rows of 28 each.
  assert_eq!(shown.rest().as_deref(), Some("25 more lines"));
  shown.screen.picture("approval-files");
  shown.screen.scroll("asks-body", 28.0);
  shown.screen.settle();
  assert_eq!(shown.rest().as_deref(), Some("24 more lines"));
  shown.screen.scroll("asks-body", 100_000.0);
  shown.screen.settle();
  assert_eq!(shown.rest().as_deref(), Some("25 lines above"));

  let command = code("Run", numbered(20)).beside(r"in E:\code\other");
  let words = want("Search the web for", About::Words("ferry\n".repeat(10)));
  shown.comes(2, [command, words].into_iter().chain(files()).collect::<Vec<_>>());
  // The command stands folded, and of the words three lines are seen.
  assert_eq!(shown.rest().as_deref(), Some("37 more lines"));
  shown.screen.resize(760, 1000);
  shown.screen.settle();
  assert_eq!(shown.rest().as_deref(), Some("35 more lines"));
}

#[test]
fn approval_scrolls_with_the_keys() {
  let mut shown = row((720, 480), [code("Run", numbered(300))]);
  shown.screen.key("Tab");
  assert_eq!(shown.screen.focus().as_deref(), Some("asks-more-0"));
  shown.screen.key("Enter");
  shown.screen.settle();
  assert_eq!(shown.screen.focus().as_deref(), Some("asks-more-0"));
  shown.screen.key("Shift+Tab");
  assert_eq!(shown.screen.focus().as_deref(), Some("asks-body"));
  shown.screen.key("End");
  shown.screen.settle();
  assert_eq!(shown.rest().as_deref(), Some("290 lines above"));
  for next in ["asks-more-0", "asks-deny", "asks-allow", "asks-offers", "other"] {
    shown.screen.key("Tab");
    assert_eq!(shown.screen.focus().as_deref(), Some(next));
  }
  let mut short = row((720, 480), [code("Run", "ls")]);
  short.screen.key("Tab");
  assert_eq!(
    short.screen.focus().as_deref(),
    Some("asks-deny"),
    "there is nothing to scroll"
  );
}

fn explained(command: &str) -> Want {
  explained_as(command, "Runs the tests")
}

fn explained_as(command: &str, says: &str) -> Want {
  Want {
    explained: Some(Explained {
      command: command.to_owned(),
      agent: "Codex".to_owned(),
      says: says.to_owned(),
    }),
    ..code("Run", command)
  }
}

#[test]
fn approval_says_what_the_agent_says_of_its_command() {
  const SAID: &str = "Codex: Runs the tests";
  let long = numbered(300);
  for (name, command, begins) in [("short", "cargo test", "cargo test"), ("long", &*long, "echo 300")] {
    let mut shown = row((720, 480), [explained(command)]);
    let mut without = row((720, 480), [code("Run", command)]);
    assert_eq!(shown.screen.text("asks"), without.screen.text("asks"), "{name}");
    assert_eq!(shown.screen.bounds("asks"), without.screen.bounds("asks"), "{name}");
    let place = shown.screen.bounds("asks-command-0");
    shown.screen.hover_at(place.x + 20.0, place.y + 10.0);
    let mut waited = Duration::ZERO;
    while !shown.screen.shows(SAID) {
      assert!(waited < Duration::from_secs(5), "{name}: {}", shown.screen.outline());
      shown.screen.wait(HALF_A_SECOND);
      waited += HALF_A_SECOND;
    }
    assert_eq!(shown.screen.texts().matches(begins).count(), 2, "{name}");
    shown.screen.picture(&format!("approval-explained-{name}"));
    shown.screen.leave();
    shown.screen.wait(HALF_A_SECOND);
    // It fades out, and nothing but the pointer asks for a frame here.
    shown.screen.hover("other");
    assert!(!shown.screen.shows(SAID), "{name}");

    while shown.screen.focus().as_deref() != Some("asks-command-0") {
      shown.screen.key("Tab");
    }
    let mut waited = Duration::ZERO;
    while !shown.screen.shows(SAID) {
      assert!(waited < Duration::from_secs(5), "{name}: {}", shown.screen.outline());
      shown.screen.wait(HALF_A_SECOND);
      waited += HALF_A_SECOND;
    }
    shown.takes(|screen| screen.key("Tab"), &[]);
    if name == "long" {
      assert_eq!(shown.screen.focus().as_deref(), Some("asks-more-0"), "{name}");
      shown.takes(|screen| screen.key("Tab"), &[]);
    }
    assert_eq!(shown.screen.focus().as_deref(), Some("asks-deny"), "{name}");
  }
}

const COMMAND: &str = "asks-command-0";
const CARD: &str = "card-asks-command-0";

fn waits_long(shown: &mut Shown) {
  for _ in 0..4 {
    shown.screen.wait(HALF_A_SECOND);
  }
}

#[test]
fn approval_shows_no_card_for_what_moves_under_a_pointer_that_rests() {
  for command in [numbered(30), numbered(5), "cargo test".to_owned()] {
    let mut shown = row((720, 480), [explained(&command)]);
    shown.is_there.set(false);
    shown.screen.settle();
    shown.screen.hover_at(120.0, 22.0);
    shown.is_there.set(true);
    shown.screen.settle();
    waits_long(&mut shown);
    let place = shown.screen.bounds(COMMAND);
    assert!(place.x < 120.0 && place.y < 22.0, "{place:?}");
    assert!(!shown.screen.is_there(CARD), "{command}");
    shown.screen.hover_at(121.0, 22.0);
    waits_long(&mut shown);
    assert!(shown.screen.is_there(CARD), "{command}");
  }
}

#[test]
fn approval_shows_no_card_after_more_lines_until_the_pointer_moves() {
  let mut shown = row_below(400.0, (720, 900), [explained(&numbered(30))]);
  shown.screen.hover("asks-more-0");
  waits_long(&mut shown);
  assert!(shown.screen.is_there(CARD), "as before the press");
  let more = shown.screen.bounds("asks-more-0");
  let (x, y) = (more.x + 40.0, more.y + more.height / 2.0);
  shown.screen.click_at(x, y, MouseButton::Left, 1);
  waits_long(&mut shown);
  assert_eq!(shown.screen.label("asks-more-0"), "Show less");
  assert!(!shown.screen.is_there(CARD));
  shown.screen.hover_at(x + 1.0, y);
  assert!(!shown.screen.is_there(CARD), "a hand is not still as it presses");
  waits_long(&mut shown);
  assert!(shown.screen.is_there(CARD));
}

#[test]
fn approval_keeps_the_card_while_the_pointer_goes_into_it_and_back() {
  let mut shown = row((720, 480), [explained(&numbered(30))]);
  shown.screen.hover(COMMAND);
  waits_long(&mut shown);
  let command = shown.screen.bounds(COMMAND);
  let card = shown.screen.bounds(CARD);
  for (x, y) in [
    (card.x + 40.0, card.y + 20.0),
    (command.x + 40.0, command.y + command.height - 5.0),
  ] {
    shown.screen.hover_at(x, y);
    assert!(shown.screen.is_there(CARD));
    waits_long(&mut shown);
    assert!(shown.screen.is_there(CARD));
  }
}

#[test]
fn approval_lets_the_pointer_read_the_card_of_a_command_that_is_scrolled() {
  const WHOLE: &str = "whole-asks-command-0";
  for (above, free) in [(0.0, 690.0), (400.0, 10.0)] {
    for down in [0.0, 60.0, 100_000.0] {
      let case = format!("{above} below the top, scrolled {down}");
      let mut shown = row_below(above, (720, 700), [explained(&numbered(300))]);
      shown.screen.click("asks-more-0");
      shown.screen.settle();
      shown.screen.scroll("asks-body", down);
      shown.screen.settle();
      let body = shown.screen.bounds("asks-body");
      for x in [90.0, 91.0] {
        shown.screen.hover_at(body.x + x, body.y + body.height / 2.0);
      }
      waits_long(&mut shown);
      let (x, y) = shown.screen.bounds(WHOLE).center();
      shown.screen.hover_at(x, y);
      waits_long(&mut shown);
      assert!(shown.screen.is_there(CARD), "{case}");
      let top = shown.screen.bounds("whole-asks-command-0-says").y;
      shown.screen.turn_wheel(WHOLE, 100.0);
      waits_long(&mut shown);
      let now = shown.screen.bounds("whole-asks-command-0-says").y;
      assert!(now < top - 50.0, "{case}: {top} to {now}");
      shown.screen.hover_at(710.0, free);
      waits_long(&mut shown);
      assert!(!shown.screen.is_there(CARD), "{case}");
      shown.screen.hover_at(body.x + 90.0, body.y + body.height / 2.0);
      waits_long(&mut shown);
      assert!(shown.screen.is_there(CARD), "{case}");
      shown.screen.key("Escape");
      waits_long(&mut shown);
      assert!(!shown.screen.is_there(CARD), "{case}");
    }
  }
}

#[test]
fn approval_is_never_covered_by_the_card_of_its_command() {
  is_never_covered((1100, 800));
}

#[test]
fn approval_is_never_covered_in_a_narrow_window() {
  is_never_covered((420, 640));
}

#[test]
fn approval_is_never_covered_in_a_low_window() {
  is_never_covered((720, 480));
}

fn is_never_covered(size: (u32, u32)) {
  let says = "Runs the tests of the import again and again ".repeat(4);
  for (named, command) in [
    ("one line", "cargo test".to_owned()),
    ("small", numbered(12)),
    ("one long line", "cargo test --workspace ".repeat(25)),
    ("long", numbered(300)),
  ] {
    for share in [0.0, 0.3, 0.6] {
      for (is_open, scrolled) in [(false, 0.0), (true, 0.0), (true, 60.0), (true, 100_000.0)] {
        let case = format!("{named} in {size:?}, {share} down, open: {is_open}, scrolled: {scrolled}");
        let mut shown = row_below(size.1 as f32 * share, size, [explained_as(&command, &says)]);
        if is_open {
          if !shown.screen.is_there("asks-more-0") {
            continue;
          }
          shown.screen.click("asks-more-0");
          shown.screen.settle();
          shown.screen.scroll("asks-body", scrolled);
          shown.screen.settle();
        }
        shown.is_seen();
        let body = shown.screen.bounds("asks-body");
        shown.screen.hover_at(body.x + 90.0, body.y + 14.0);
        shown.screen.hover_at(body.x + 91.0, body.y + 14.0);
        waits_long(&mut shown);
        assert!(shown.screen.is_there(CARD), "{case}");
        let (asks, card) = (shown.screen.bounds("asks"), shown.screen.bounds(CARD));
        let away = (card.y - asks.y - asks.height).max(asks.y - card.y - card.height);
        assert!((8.0..80.0).contains(&away), "{case}: {card:?} {asks:?}");
        assert!(
          card.y >= 0.0 && card.y + card.height <= size.1 as f32 && card.x + card.width <= size.0 as f32,
          "{case}: {card:?}"
        );
        assert!(card.height >= 16.0, "{case}: {card:?}");
        if named == "long" {
          let command = shown.screen.bounds("whole-asks-command-0");
          assert!(command.height >= 18.0, "{case}: {command:?}");
        }
        if share == 0.3 {
          shown.screen.picture(&format!(
            "approval-card-{}-{}-{is_open}-{scrolled}",
            named.replace(' ', "-"),
            size.0
          ));
        }
        shown.takes(|screen| screen.click("asks-deny"), &[(1, Press::Deny)]);
      }
    }
  }
}

#[test]
fn approval_shows_nothing_of_the_command_before() {
  let mut shown = row((720, 480), [explained("cargo test")]);
  let place = shown.screen.bounds("asks-command-0");
  shown.screen.hover_at(place.x + 20.0, place.y + 10.0);
  shown.screen.wait(HALF_A_SECOND);
  shown.screen.wait(HALF_A_SECOND);
  assert!(shown.screen.shows("Codex: Runs the tests"));
  shown.change(|asks| {
    (asks.number, asks.can_be_allowed) = (2, When::NotYet);
    asks.wants = [code("Run", "cargo run")].into();
  });
  shown.screen.wait(HALF_A_SECOND);
  shown.screen.hover_at(place.x + 21.0, place.y + 10.0);
  shown.screen.wait(HALF_A_SECOND);
  let texts = shown.screen.texts();
  assert!(
    !texts.contains("Runs the tests") && !texts.contains("Look at the change"),
    "{texts}"
  );
}

#[test]
fn approval_scrolls_with_the_wheel_held_down_and_is_not_answered() {
  let mut shown = row((720, 480), [code("Run", numbered(300))]);
  shown.screen.click("asks-more-0");
  shown.screen.settle();
  shown.screen.click("other");
  shown.is_seen();
  shown.takes(
    |screen| {
      screen.drag_wheel("asks-body", (0.0, 100.0));
      screen.press_wheel("asks-allow");
      screen.release_wheel();
    },
    &[],
  );
  let rest = shown.rest().unwrap();
  let more: usize = rest.strip_suffix(" more lines").unwrap().parse().unwrap();
  assert!(more < 288, "{more}");
  assert_eq!(shown.screen.focus().as_deref(), Some("other"));
}

#[test]
fn approval_can_be_read_to_the_end() {
  let hides = format!("echo done\u{200f}\u{200f}{}&& rm -rf ~", " ".repeat(400));
  let letters = "x".repeat(4000);
  for (command, name, more) in [
    (&*letters, "letters", Some("46 more lines")),
    (&*numbered(300), "lines", Some("288 more lines")),
    (&*hides, "hides", None),
  ] {
    let mut shown = row((720, 480), [code("Run", command)]);
    let was_folded = shown.screen.is_there("asks-more-0");
    if was_folded {
      shown.screen.click("asks-more-0");
      shown.screen.settle();
    }
    shown.screen.picture(&format!("approval-{name}"));
    assert_eq!(shown.rest().as_deref(), more, "{name}");
    if more.is_some() {
      if was_folded {
        assert_eq!(shown.screen.focus().as_deref(), Some("asks-more-0"));
        shown.screen.key("Shift+Tab");
      } else {
        shown.screen.key("Tab");
      }
      assert_eq!(shown.screen.focus().as_deref(), Some("asks-body"), "{name}");
      shown.screen.key("End");
      shown.screen.settle();
      assert!(shown.rest().unwrap().ends_with(" lines above"), "{name}");
      shown.screen.picture(&format!("approval-{name}-end"));
    }
  }
  let mut shown = row((720, 480), [code("Run", hides)]);
  let says = shown.screen.text("asks-body");
  assert!(says.contains(r"echo done\u{200F}\u{200F}"), "{says}");
  assert!(says.contains("&& rm -rf ~"), "{says}");
  assert!(says.contains("400 spaces"), "{says}");
  assert_eq!(shown.screen.bounds("asks").height, 44.0);
}

#[test]
fn approval_gives_many_spaces_and_lines_as_their_number() {
  let hidden = |text: &str| {
    let mut shown = row((760, 900), [code("Run", text)]);
    let was_folded = shown.screen.is_there("asks-more-0");
    if was_folded {
      shown.screen.click("asks-more-0");
      shown.screen.settle();
    }
    let says = shown.screen.text("asks-body");
    let says = says.strip_prefix("Run ").unwrap();
    match was_folded {
      true => {
        let control = shown.screen.text("asks-more-0");
        says.strip_suffix(&control).unwrap().trim_end().to_owned()
      }
      false => says.to_owned(),
    }
  };
  let same = "if a:\n                deep\n\n\n\tb";
  assert_eq!(hidden(same), same);
  assert_eq!(hidden("a\r\nb\r\n"), "a\nb");
  assert_eq!(hidden("a\rb"), r"a\u{D}b");
  for (text, says) in [
    (format!("a{}b", " ".repeat(1200)), "1,200 spaces"),
    (format!("a{}b", "\t".repeat(30)), "30 tabs"),
    (format!("a{}\t", " ".repeat(30)), "30 spaces and 1 tab"),
    (format!("a{}b", "\n".repeat(13)), "12 empty lines"),
    (format!("a\n{}b", "  \t\r\n".repeat(4)), "4 empty lines"),
    (format!("a{}", "\n".repeat(5)), "4 empty lines"),
    (format!("a\n{}\nb", " ".repeat(40)), "40 spaces"),
    // A space behind it makes a command of its own out of the next line.
    ("echo \\ \nrm -rf ~".to_owned(), "1 space"),
    ("a\n\t\nb".to_owned(), "1 tab"),
    ("a ".to_owned(), "1 space"),
  ] {
    let shown = hidden(&text);
    assert!(shown.ends_with(&format!(" {says}")), "{shown:?}");
    assert_eq!(shown.matches('\u{fffc}').count(), 1, "{shown:?}");
  }
  // Only what the row says itself stands in an element of its own.
  assert_eq!(hidden("a 400 spaces b"), "a 400 spaces b");
  assert_eq!(hidden("a\u{fffc}b"), r"a\u{FFFC}b");
}

#[test]
fn approval_shows_what_is_only_blank() {
  for (about, says) in [
    (About::Code(String::new()), "nothing"),
    (About::Code("\n".to_owned()), "1 empty line"),
    (About::Code(" \r\n\t\n".to_owned()), "2 empty lines"),
    (About::Code("  ".to_owned()), "2 spaces"),
    (About::Words("\n".to_owned()), "1 empty line"),
    (About::Typed(String::new()), "nothing"),
    (About::Typed("\t".to_owned()), "1 tab"),
  ] {
    let mut shown = row((760, 900), [want("Type", about.clone())]);
    let shows = shown.screen.text("asks-body");
    assert_eq!(shows, format!("Type \u{fffc} {says}"), "{about:?}");
    assert_eq!(shown.screen.bounds("asks").height, 44.0, "{about:?}");
  }
}

#[test]
fn approval_shows_the_enter_at_the_end_of_what_is_typed() {
  let typed = |text: &str| {
    let shown = row((760, 900), [want("Type", About::Typed(text.to_owned()))]);
    let says = shown.screen.text("asks-body");
    says.strip_prefix("Type ").unwrap().to_owned()
  };
  assert_eq!(typed("y"), "y");
  assert_eq!(typed("y\n"), "y\u{fffc} Enter");
  assert_eq!(typed("y\r\n"), "y\u{fffc} Enter");
  assert_eq!(typed("\n"), "\u{fffc} Enter");
  assert_eq!(typed("y\nn"), "y\nn");
  assert_eq!(typed("y\nn\n"), "y\nn\u{fffc} Enter");
  assert_eq!(typed("y\n\n"), "y\n\u{fffc} Enter");
  let long = typed("y\n\n\n\n\n");
  assert!(long.ends_with("3 empty lines Enter"), "{long}");
}

#[test]
fn approval_shows_each_key_at_its_place_and_tells_it_from_the_same_text() {
  let pressed = |typed: &[Typed]| {
    let shown = row((760, 900), [want("Type", About::Pressed(typed.to_vec()))]);
    let says = shown.screen.text("asks-body");
    says.strip_prefix("Type ").unwrap().to_owned()
  };
  let (text, key) = (
    |text: &str| Typed::Text(text.into()),
    |name: &str| Typed::Key(name.into()),
  );
  assert_eq!(pressed(&[text("dir"), key("Enter")]), "dir\u{fffc} Enter");
  assert_eq!(pressed(&[key("Ctrl+C")]), "\u{fffc} Ctrl+C");
  assert_eq!(pressed(&[text("Ctrl+C")]), "Ctrl+C");
  assert_eq!(
    pressed(&[text("a"), key("Enter"), text("b\u{202e}"), key("Tab"), key("Enter")]),
    "a\u{fffc}\nb\\u{202E}\u{fffc}\u{fffc} Enter Tab Enter"
  );
}

fn listed(name: &str, text: &str) -> Listed {
  Listed {
    name: name.to_owned(),
    text: text.to_owned(),
    mark: None,
  }
}

fn sends(all: impl Into<Vec<Listed>>) -> Want {
  let (tool, sent) = ("GitHub create_issue".to_owned(), all.into());
  want("Use", About::ToolWith { tool, sent })
}

#[test]
fn approval_lists_texts_with_all_that_is_in_them() {
  for (text, says) in [
    ("a\nb", "a\nb"),
    ("a\n\n  b", "a\n\n  b"),
    ("a\nb\n", "a\nb\u{fffc} 1 line end"),
    (
      "a\r\nb\r\n \t\r\n",
      "a\nb\u{fffc}\u{fffc} 2 line ends 1 space and 1 tab",
    ),
    ("a\nb\r", "a\nb\\u{D}"),
    ("a\n\n\n\nb", "a\n\u{fffc}\nb 3 empty lines"),
    ("a\n                    b", "a\n\u{fffc}b 20 spaces"),
    ("\n", "\u{fffc} 1 line end"),
  ] {
    let shown = row((760, 900), [sends([listed("body", text)])]);
    let shows = shown.screen.text("asks-body");
    assert_eq!(shows, format!("Use GitHub create_issue body {says}"), "{text:?}");
  }
  let as_text = Listed {
    mark: Some("as text".to_owned()),
    ..listed("config", "5")
  };
  let shown = row((760, 900), [sends([as_text])]);
  assert_eq!(
    shown.screen.text("asks-body"),
    "Use GitHub create_issue config \u{fffc} as text 5"
  );
}

#[test]
fn approval_goes_on_with_a_long_text_under_its_beginning() {
  let long = "one two three four five six ".repeat(12);
  let long = long.trim();
  let name = "a_name_that_is_longer_than_the_others_by_far";
  let as_text = Listed {
    mark: Some("as text".to_owned()),
    ..listed("data", long)
  };
  let mut shown = row(
    (560, 2400),
    [sends([
      listed("title", "Rows"),
      listed("body", long),
      listed(name, long),
      as_text,
      listed("", long),
    ])],
  );
  let quads = shown.screen.painted();
  let of = |says: &str| -> Vec<&Quad> {
    let quads = quads.iter().filter(|quad| said_by(quad).as_deref() == Some(says));
    quads.collect()
  };
  let at = |says: &str| of(says)[0].x;
  let letter = (at("title") - at("GitHub create_issue")) / 2.0;
  let begins = at("Rows");
  assert_eq!(
    ((begins - at("title")) / letter).round(),
    7.0,
    "five of the name and two"
  );
  let [body, beside_name, below, nameless] = of(long)[..] else {
    panic!("each is one text")
  };
  assert_eq!(body.x, begins);
  let ends = shown.screen.bounds("asks-deny").x;
  for text in [body, beside_name, below, nameless] {
    assert!(text.height > 2.0 * LINE && text.x + text.width <= ends, "at {}", text.y);
  }
  let own = of(name)[0];
  assert!(beside_name.x >= own.x + own.width + 2.0 * letter - 0.5);
  assert_eq!(beside_name.y, own.y);
  assert_eq!(((below.x - at("title")) / letter).round(), 2.0);
  assert_eq!(nameless.x, at("title"));
  assert_eq!(shown.screen.sticks_out_of("asks"), [""; 0]);
  shown.screen.picture("approval-long-value");
}

#[test]
fn approval_begins_each_line_at_the_left() {
  let begins = |about: About, beside: &str| {
    let shown = row((760, 900), [want("Run", about).beside(beside)]);
    let says = shown.screen.text("asks-body");
    says.strip_prefix("Run ").unwrap().to_owned()
  };
  let hebrew = "\u{5e9}\u{5dc}\u{5d5}\u{5dd}";
  let (command, path) = (format!("{hebrew} && rm -rf ~"), format!("{hebrew}/Cargo.toml"));
  assert_eq!(
    begins(About::Code(format!("ls\n{command}")), "here"),
    format!("ls\n\u{200e}{command} here")
  );
  assert_eq!(
    begins(About::Typed(command.clone()), "here"),
    format!("\u{200e}{command} here")
  );
  assert_eq!(
    begins(About::Link(path.clone()), &path),
    format!("\u{200e}{path} \u{200e}{path}")
  );
  assert_eq!(begins(About::Words(command.clone()), "here"), format!("{command} here"));

  let mut shown = row((760, 900), [edit(&path).beside(&path)]);
  shown.change(|asks| {
    asks.refused = Some(path.clone());
    asks.offers = [Offer {
      detail: Some(path.clone()),
      ..offer("Trust this folder")
    }]
    .into();
  });
  shown.is_seen();
  shown.screen.click("asks-offers");
  shown.screen.settle();
  shown.screen.picture("approval-from-the-left");
  let marked = shown.screen.texts().matches(&format!("\u{200e}{path}")).count();
  assert_eq!(marked, 4, "{}", shown.screen.texts());
}

#[test]
fn approval_says_what_was_left_out() {
  let large = Want {
    left_out_bytes: Some(4_200_000),
    ..edit("sailings.json")
  };
  let shown = row((760, 900), [large]);
  let says = shown.screen.text("asks-body");
  assert_eq!(says, "Edit sailings.json 4.2 MB left out, too large to be shown");
}

#[test]
fn approval_fits_into_a_narrow_window() {
  let long = r"E:\a\".to_owned() + &"long".repeat(62);
  let mut wants = vec![
    code("Search the web for", "ferry ".repeat(40)).beside(&long),
    edit(&long).beside(&long),
    want("Use", About::Words("W".repeat(300))),
  ];
  wants.extend((0..100).map(|at| want("Read", About::Link(format!("{at}.csv")))));
  let mut shown = row((420, 480), wants);
  shown.change(|asks| {
    asks.asked_by = Some(format!("{} · DeepSeek", "Name".repeat(40)));
    asks.refused = Some("The runner, which does the work, has stopped. ".repeat(3));
    asks.offers = [Offer {
      detail: Some("folder".repeat(40)),
      note: Some("Commands aren’t sandboxed. ".repeat(5)),
      ..offer(&"Allow this ".repeat(30))
    }]
    .into();
  });
  shown.screen.picture("approval-narrow");
  let out = shown.screen.sticks_out_of("asks");
  assert!(out.is_empty(), "{out:#?}");
  let room = shown.screen.bounds("asks-body");
  let link = shown.screen.bounds("asks-link-1");
  assert!(
    link.x >= room.x && link.x + link.width <= room.x + room.width,
    "{link:?}"
  );
  assert!(link.height > 3.0 * 18.0, "it goes on in the next line: {link:?}");
  shown.takes(
    |screen| screen.click("asks-link-102"),
    &[(1, Press::Link { want: 102 })],
  );
}

#[test]
fn approval_is_allowed_and_denied() {
  let mut shown = row((760, 900), [code("Run", "ls")]);
  shown.is_seen();
  shown.takes(|screen| screen.click("asks-allow"), &[(1, Press::Allow)]);
  shown.takes(|screen| screen.click("asks-deny"), &[(1, Press::Deny)]);
  shown.comes(7, [code("Run", "pwd")]);
  shown.is_seen();
  shown.takes(|screen| screen.click("asks-allow"), &[(7, Press::Allow)]);
}

#[test]
fn approval_takes_ctrl_enter_wherever_the_focus_is() {
  let mut shown = row((760, 900), [code("Run", "ls")]);
  shown.is_seen();
  assert_eq!(shown.screen.focus(), None, "it takes no focus as it comes");
  shown.takes(|screen| screen.key("Enter"), &[]);
  shown.takes(|screen| screen.key("Ctrl+Enter"), &[(1, Press::Allow)]);
  shown.takes(|screen| screen.hold("Ctrl+Enter", 5), &[(1, Press::Allow)]);
  shown.screen.key("Tab");
  assert_eq!(shown.screen.focus().as_deref(), Some("asks-deny"));
  shown.takes(|screen| screen.key("Ctrl+Enter"), &[(1, Press::Allow)]);
  shown.takes(|screen| screen.key("Enter"), &[(1, Press::Deny)]);
  shown.takes(|screen| screen.key("Space"), &[(1, Press::Deny)]);
  shown.screen.click("other");
  shown.takes(|screen| screen.key("Enter"), &[]);
  shown.comes(2, [code("Run", "pwd")]);
  assert_eq!(shown.screen.focus().as_deref(), Some("other"));
}

#[test]
fn approval_leaves_the_focus_on_its_button_for_the_next_one() {
  let mut shown = row((760, 900), [code("Run", "ls")]);
  shown.is_seen();
  shown.screen.key("Tab");
  shown.screen.key("Tab");
  shown.takes(|screen| screen.key("Enter"), &[(1, Press::Allow)]);
  shown.change(|asks| asks.answering = Some(Press::Allow));
  assert_eq!(shown.screen.focus().as_deref(), Some("asks-allow"));
  shown.change(|asks| {
    (asks.answering, asks.can_be_allowed) = (None, When::NotYet);
    (asks.number, asks.wants) = (2, [edit("csv.rs")].into());
  });
  assert_eq!(shown.screen.focus().as_deref(), Some("asks-allow"));
  shown.is_seen();
  shown.takes(|screen| screen.key("Enter"), &[]);
  shown.change(|asks| asks.can_be_allowed = When::Now);
  shown.is_seen();
  shown.takes(|screen| screen.key("Enter"), &[(2, Press::Allow)]);
}

#[test]
fn approval_leaves_the_focus_where_it_is_when_the_answer_is_refused() {
  let refused = |shown: &mut Shown| {
    shown.change(|asks| (asks.answering, asks.refused) = (None, Some("It has stopped.".to_owned())));
  };
  let mut shown = row((760, 900), [code("Run", "ls")]);
  shown.is_seen();
  shown.screen.key("Tab");
  shown.takes(|screen| screen.key("Ctrl+Enter"), &[(1, Press::Allow)]);
  shown.change(|asks| asks.answering = Some(Press::Allow));
  assert_eq!(shown.screen.focus().as_deref(), Some("asks-deny"));
  shown.takes(|screen| screen.key("Enter"), &[]);
  refused(&mut shown);
  shown.takes(|screen| screen.key("Enter"), &[(1, Press::Deny)]);

  shown.screen.key("Tab");
  shown.screen.key("Tab");
  shown.takes(
    |screen| {
      screen.key("Enter");
      screen.key("Down");
      screen.key("Enter");
    },
    &[(1, Press::Offer(0))],
  );
  shown.change(|asks| asks.answering = Some(Press::Offer(0)));
  assert_eq!(shown.screen.focus().as_deref(), Some("asks-offers"));
  shown.takes(|screen| screen.key("Enter"), &[]);
  assert!(!shown.screen.is_there("asks-once"), "it opens nothing meanwhile");
  refused(&mut shown);
  shown.takes(|screen| screen.key("Enter"), &[]);
  assert!(shown.screen.is_there("asks-once"));
  shown.change(|asks| asks.can_be_allowed = When::NotYet);
  assert!(
    !shown.screen.is_there("asks-once"),
    "nothing in it can be taken any more"
  );
  assert_eq!(shown.screen.focus().as_deref(), Some("asks-offers"));
}

#[test]
fn approval_leaves_the_focus_alone_when_a_dimmed_button_is_pressed() {
  let mut shown = row((760, 900), [edit("csv.rs")]);
  shown.change(|asks| asks.can_be_allowed = When::NotYet);
  shown.is_seen();
  shown.screen.click("other");
  for part in ["asks-allow", "asks-offers"] {
    shown.takes(|screen| screen.click(part), &[]);
    assert_eq!(shown.screen.focus().as_deref(), Some("other"), "{part}");
  }
}

#[test]
fn approval_offers_more_in_the_menu() {
  let mut shown = row((760, 900), [code("Run", "ls")]);
  shown.change(|asks| {
    let sandbox = Offer {
      note: Some("Commands aren’t sandboxed.".to_owned()),
      ..offer("Allow this command in this chat")
    };
    let folder = Offer {
      detail: Some("ferry-archive".to_owned()),
      ..offer("Trust this folder")
    };
    asks.offers = [sandbox, folder].into();
  });
  shown.is_seen();
  assert!(!shown.screen.is_there("asks-once"));
  shown.screen.click("asks-offers");
  shown.screen.settle();
  shown.screen.picture("approval-menu");
  for says in [
    "Allow once",
    &written_with_ctrl("Enter"),
    "Commands aren’t sandboxed.",
    "Trust this folder",
    "ferry-archive",
  ] {
    assert!(shown.screen.shows(says), "{says}");
  }
  assert_eq!(shown.screen.bounds("asks-menu").width, 260.0);
  shown.takes(|screen| screen.click("asks-offer-1"), &[(1, Press::Offer(1))]);
  assert!(!shown.screen.is_there("asks-once"), "it closes");
  shown.takes(
    |screen| {
      screen.click("asks-offers");
      screen.key("Enter");
    },
    &[(1, Press::Allow)],
  );
  shown.takes(
    |screen| {
      screen.key("Enter");
      screen.key("Down");
      screen.key("Enter");
    },
    &[(1, Press::Offer(0))],
  );
  shown.change(|asks| asks.instead_of_once = Some("Allow this message and its answer".to_owned()));
  shown.is_seen();
  shown.takes(
    |screen| {
      screen.click("asks-offers");
      assert!(!screen.shows("Allow once"));
      assert!(screen.text("asks-once").contains("Allow this message and its answer"));
      screen.key("Enter");
    },
    &[(1, Press::Allow)],
  );
  // The key that stands beside "Allow once" does that also while another one has the focus.
  shown.takes(
    |screen| {
      screen.key("Enter");
      screen.key("Down");
      screen.key("Ctrl+Enter");
    },
    &[(1, Press::Allow)],
  );
  shown.takes(
    |screen| {
      screen.key("Enter");
      screen.key("Esc");
    },
    &[],
  );
  assert_eq!(shown.screen.focus().as_deref(), Some("asks-offers"));
}

#[test]
fn approval_offers_a_folder_of_any_name() {
  let mut shown = row((760, 900), [code("Run", "ls")]);
  shown.change(|asks| {
    asks.offers = [Offer {
      detail: Some("ferry-archive-of-the-harbour-office-".repeat(3)),
      ..offer("Trust this folder")
    }]
    .into();
  });
  shown.is_seen();
  shown.screen.click("asks-offers");
  shown.screen.settle();
  shown.screen.picture("approval-menu-long-folder");
  assert_eq!(shown.screen.bounds("asks-menu").width, 320.0);
  assert_eq!(shown.screen.sticks_out_of("asks-menu"), [""; 0]);
}

#[test]
fn approval_offers_only_once_without_more() {
  let mut shown = row((760, 900), [code("Run", "ls")]);
  shown.change(|asks| asks.offers = Arc::new([]));
  shown.is_seen();
  assert!(!shown.screen.is_there("asks-offers"));
  shown.takes(|screen| screen.click("asks-allow"), &[(1, Press::Allow)]);
}

fn goes_on(verb: &str, message: &str, end: Option<&str>) -> Want {
  let words = message.to_owned();
  let end = end.map(str::to_owned);
  want(verb, About::Message { words, end })
}

#[test]
fn approval_of_a_message_for_later_has_the_whole_width_for_long_words() {
  let long = "Read import.log of last night. If a line was skipped or the import didn’t run, find out why, and say which ferries \
              are missing because of it. Change nothing before I have seen it.";
  let short = "Look whether the new files are there.";
  let end = Some("6 times, the last today at 17:20.");
  let series = "Go on every 30 minutes with";
  for (message, width, high, is_beside) in [
    (goes_on("Go on tomorrow at 9:00 with", short, None), 760, 44.0, true),
    (goes_on(series, short, end), 760, 68.0, true),
    (goes_on(series, long, end), 760, 116.0, false),
    (goes_on(series, "Look.\nTell me.", None), 760, 92.0, false),
    (goes_on(series, short, end), 400, 96.0, false),
  ] {
    let mut shown = row((width, 900), [message.clone()]);
    shown.change(|asks| asks.offers = Arc::new([]));
    shown.screen.settle();
    assert_eq!(shown.screen.bounds("asks").height, high, "{message:?} at {width}");
    let (body, deny) = (shown.screen.bounds("asks-body"), shown.screen.bounds("asks-deny"));
    assert_eq!(body.x + body.width <= deny.x, is_beside, "{message:?} at {width}");
    let About::Message { words, end } = &message.about else {
      unreachable!()
    };
    let said = shown.screen.text("asks").replace('\n', " ");
    let begins = if is_beside { "" } else { "Deny Allow " };
    let mut says = format!("{} {begins}{}", message.verb, words.replace('\n', " "));
    if let Some(end) = end {
      says = format!("{says} {end}");
    }
    assert!(said.contains(&says), "{said}");
    assert_eq!(shown.screen.sticks_out_of("asks"), Vec::<String>::new());
  }

  let mut shown = row((720, 480), [goes_on(series, &numbered(60), end)]);
  shown.change(|asks| asks.offers = Arc::new([]));
  shown.screen.settle();
  assert_eq!(shown.screen.bounds("asks").height, 240.0);
  assert_eq!(shown.rest().as_deref(), Some("52 more lines"));
  shown.screen.picture("approval-message-long");
  shown.screen.scroll("asks-body", 100_000.0);
  shown.screen.settle();
  assert_eq!(shown.rest().as_deref(), Some("52 lines above"));
}

#[test]
fn approval_takes_nothing_for_half_a_second() {
  let ways: [fn(&mut Screen); 4] = [
    |screen| screen.click("asks-allow"),
    |screen| screen.click("asks-deny"),
    |screen| screen.key("Ctrl+Enter"),
    |screen| {
      screen.click("asks-offers");
      screen.click("asks-offer-0");
    },
  ];
  let comes: [fn(&mut Shown); 4] = [
    |_| {},
    |shown| shown.comes(2, [code("Run", "ls")]),
    |shown| shown.comes(1, [code("Run", "rm -rf ~")]),
    |shown| shown.change(|asks| asks.asked_by = Some("tests · DeepSeek".to_owned())),
  ];
  for (at, comes) in comes.into_iter().enumerate() {
    let mut shown = row((760, 900), [code("Run", "ls")]);
    if at > 0 {
      shown.is_seen();
    }
    comes(&mut shown);
    for way in ways {
      shown.takes(way, &[]);
    }
    shown.screen.wait(HALF_A_SECOND - Duration::from_millis(1));
    for way in ways {
      shown.takes(way, &[]);
    }
    shown.screen.wait(Duration::from_millis(1));
    // It is laid out anew by this, but it is no new sight.
    shown.screen.resize(700, 800);
    shown.takes(ways[2], &[(shown.asks.get_untracked().number, Press::Allow)]);
  }
}

#[test]
fn approval_takes_nothing_for_half_a_second_after_the_clock_was_set_back() {
  let allows = |screen: &mut Screen| screen.click("asks-allow");
  let mut shown = row((760, 900), [code("Run", "ls")]);
  shown.is_seen();
  shown.comes(2, [code("Run", "rm -rf ~")]);
  shown.screen.backstage.at("2026-03-12 13:20");
  shown.takes(allows, &[]);
  shown.screen.wait(HALF_A_SECOND - Duration::from_millis(1));
  shown.takes(allows, &[]);
  shown.screen.wait(Duration::from_millis(1));
  shown.takes(allows, &[(2, Press::Allow)]);
}

#[test]
fn approval_closes_the_menu_when_another_comes() {
  let mut shown = row((760, 900), [code("Run", "ls")]);
  shown.is_seen();
  shown.screen.click("asks-offers");
  assert!(shown.screen.is_there("asks-offer-0"));
  shown.comes(2, [code("Run", "rm -rf ~")]);
  shown.screen.wait(HALF_A_SECOND);
  assert!(!shown.screen.is_there("asks-offer-0"));
}

#[test]
fn approval_is_not_allowed_with_a_press_that_began_before() {
  let pressed = Pressed::default();
  let on_press: OnPress = {
    let pressed = pressed.clone();
    Arc::new(move |number, press, _: Option<&ElementRef>| pressed.0.lock().unwrap().push((number, press)))
  };
  let (number, moves) = (Signal::new(1), Signal::new(true));
  let on_lost_focus: Arc<dyn Fn(u64) + Send + Sync> = Arc::new(|_| {});
  let clock: Arc<Mutex<Option<Clock>>> = Arc::default();
  let mut screen = Screen::of((760, 200), {
    let (number, moves, clock) = (number.clone(), moves.clone(), clock.clone());
    move |_| {
      let (next, clock, moves) = (number.clone(), clock.clone(), moves.clone());
      let asks = Approval {
        permissions: None,
        instead_of_once: None,
        id: "asks".into(),
        number: number.get(),
        agent: "Codex".to_owned(),
        asked_by: None,
        waiting_behind: 0,
        wants: [code("Run", "ls")].into(),
        offers: Arc::new([]),
        can_be_allowed: When::Now,
        can_be_answered: true,
        answering: None,
        refused: None,
        on_press: on_press.clone(),
        on_lost_focus: on_lost_focus.clone(),
      };
      Column::new()
        .on_mouse_down(move |_: MouseEvent| {
          if moves.get_untracked() {
            next.update(|number| *number += 1);
          }
        })
        .on_mouse_up(move |_: MouseEvent| clock.lock().unwrap().as_ref().unwrap().pass(HALF_A_SECOND))
        .child(asks)
        .into()
    }
  });
  *clock.lock().unwrap() = Some(screen.backstage.clock.clone());
  screen.wait(HALF_A_SECOND);
  screen.click("asks-allow");
  assert_eq!((number.get_untracked(), pressed.take()), (2, vec![]));
  moves.set(false);
  screen.click("asks-allow");
  assert_eq!(pressed.take(), [(2, Press::Allow)]);
}

#[test]
fn approval_waits_until_it_can_be_allowed() {
  let mut shown = row((760, 900), [edit("csv.rs")]);
  shown.change(|asks| asks.can_be_allowed = When::NotYet);
  shown.is_seen();
  shown.takes(|screen| screen.click("asks-allow"), &[]);
  shown.takes(|screen| screen.click("asks-offers"), &[]);
  assert!(!shown.screen.is_there("asks-once"));
  shown.takes(|screen| screen.key("Ctrl+Enter"), &[]);
  shown.takes(|screen| screen.click("asks-deny"), &[(1, Press::Deny)]);
  shown.change(|asks| asks.can_be_allowed = When::Now);
  shown.takes(|screen| screen.click("asks-allow"), &[]);
  shown.is_seen();
  shown.takes(|screen| screen.click("asks-allow"), &[(1, Press::Allow)]);
}

#[test]
fn approval_leads_to_a_change_that_has_to_be_seen_first() {
  let mut shown = row((760, 900), [code("Run", "ls"), edit("csv.rs"), edit("rows.rs")]);
  let opens = [(1, Press::Link { want: 1 })];
  shown.change(|asks| asks.can_be_allowed = When::OnceSeenAgain);
  shown.is_seen();
  assert_eq!(
    shown.screen.text("asks-body"),
    "Run ls Edit csv.rs Show the change Edit rows.rs"
  );
  shown.screen.picture("approval-unseen");
  shown.takes(|screen| screen.click("asks-allow"), &[]);
  shown.takes(|screen| screen.click("asks-offers"), &[]);
  assert!(!shown.screen.is_there("asks-once"));
  shown.takes(|screen| screen.key("Ctrl+Enter"), &opens);
  shown.takes(|screen| screen.click("asks-show"), &opens);

  shown.change(|asks| asks.can_be_allowed = When::NotYet);
  assert!(!shown.screen.is_there("asks-show"));
  assert_eq!(shown.screen.focus().as_deref(), Some("asks-link-1"));
  shown.takes(|screen| screen.key("Ctrl+Enter"), &[]);
  shown.change(|asks| asks.can_be_allowed = When::Now);
  shown.takes(|screen| screen.key("Ctrl+Enter"), &[]);
  shown.takes(|screen| screen.click("asks-allow"), &[]);
  shown.is_seen();
  shown.takes(|screen| screen.key("Ctrl+Enter"), &[(1, Press::Allow)]);

  shown.change(|asks| (asks.can_be_allowed, asks.answering) = (When::OnceSeenAgain, Some(Press::Allow)));
  shown.takes(|screen| screen.key("Ctrl+Enter"), &[]);
}

#[test]
fn approval_says_why_a_change_cannot_be_allowed_before_it_is_seen() {
  const LOOK_FIRST: &str = "Look at the change before you allow it";
  let mut shown = row((760, 900), [edit("csv.rs")]);
  let rests_on = |shown: &mut Shown, part: &str| {
    shown.screen.hover("other");
    shown.screen.wait(Duration::from_secs(1));
    shown.screen.hover(part);
    shown.screen.wait(Duration::from_secs(1));
    [LOOK_FIRST, "What else to allow"].map(|says| shown.screen.shows(says))
  };
  assert_eq!(rests_on(&mut shown, "asks-allow"), [false, false]);
  assert_eq!(rests_on(&mut shown, "asks-offers"), [false, true]);
  shown.change(|asks| asks.can_be_allowed = When::OnceSeenAgain);
  for part in ["asks-allow", "asks-offers"] {
    assert_eq!(rests_on(&mut shown, part), [true, false], "{part}");
  }
  shown.screen.picture("approval-unseen-tip");
  shown.screen.hover("other");
  while shown.screen.focus().as_deref() != Some("asks-allow") {
    shown.screen.key("Tab");
  }
  shown.screen.wait(Duration::from_secs(1));
  assert!(shown.screen.shows(LOOK_FIRST));
}

#[test]
fn approval_takes_nothing_while_no_answer_can_be_given() {
  let mut shown = row((760, 900), [edit("csv.rs")]);
  shown.is_seen();
  shown.screen.click("asks-offers");
  assert!(shown.screen.is_there("asks-once"));
  shown.change(|asks| asks.can_be_answered = false);
  assert!(!shown.screen.is_there("asks-once"));
  for part in ["asks-deny", "asks-allow", "asks-offers"] {
    shown.takes(|screen| screen.click(part), &[]);
  }
  shown.takes(|screen| screen.key("Ctrl+Enter"), &[]);
  shown.takes(|screen| screen.click("asks-link-0"), &[(1, Press::Link { want: 0 })]);
  shown.change(|asks| asks.can_be_answered = true);
  shown.takes(|screen| screen.click("asks-allow"), &[]);
  shown.is_seen();
  shown.takes(|screen| screen.click("asks-allow"), &[(1, Press::Allow)]);
  shown.takes(|screen| screen.click("asks-deny"), &[(1, Press::Deny)]);
}

#[test]
fn approval_says_when_the_focus_is_lost_with_it() {
  type Does<'a> = &'a dyn Fn(&mut Screen);
  let click = |part: &'static str| move |screen: &mut Screen| screen.click(part);
  let picks = |screen: &mut Screen| {
    screen.click("asks-offers");
    screen.click("asks-offer-0");
  };
  let picks_and_leaves = |screen: &mut Screen| {
    screen.click("asks-offers");
    screen.key("Enter");
    screen.settle();
    screen.key("Tab");
  };
  let ways: [(Does, bool); 9] = [
    (&|_| {}, false),
    (&click("asks-link-0"), true),
    (&click("asks-deny"), true),
    (&click("asks-allow"), true),
    (&|screen| screen.key("Tab"), true),
    (&click("other"), false),
    (&|screen| screen.key("Ctrl+Enter"), false),
    (&picks, true),
    (&picks_and_leaves, false),
  ];
  for (at, (does, is_lost)) in ways.into_iter().enumerate() {
    let mut shown = row((760, 900), [edit("csv.rs")]);
    shown.is_seen();
    does(&mut shown.screen);
    shown.is_there.set(false);
    shown.screen.settle();
    assert!(!shown.screen.is_there("asks"));
    let expected: &[u64] = if is_lost { &[1] } else { &[] };
    assert_eq!(*shown.lost.lock().unwrap(), expected, "{at}");
  }
}

#[test]
fn approval_keeps_nothing_once_it_is_gone() {
  let mut shown = row((760, 900), [edit("csv.rs")]);
  shown.change(|asks| asks.number = 2);
  let on_press = shown.asks.with_untracked(|asks| asks.on_press.clone());
  assert!(Arc::strong_count(&on_press) > 2);
  shown.is_there.set(false);
  shown.screen.settle();
  assert_eq!(Arc::strong_count(&on_press), 2, "one here and one in the signal");
}

#[test]
fn approval_shows_the_tooltip_of_its_arrow_to_the_keyboard() {
  let mut shown = row((760, 900), [code("Run", "ls")]);
  assert!(!shown.screen.shows("What else to allow"));
  while shown.screen.focus().as_deref() != Some("asks-offers") {
    shown.screen.key("Tab");
  }
  shown.screen.wait(Duration::from_secs(1));
  assert!(shown.screen.shows("What else to allow"));
}

#[test]
fn approval_is_busy_until_the_answer_is_there() {
  let mut shown = row((760, 900), [code("Run", "ls")]);
  shown.is_seen();
  for answering in [Press::Allow, Press::Deny, Press::Offer(0)] {
    shown.change(|asks| (asks.answering, asks.refused) = (Some(answering), None));
    shown.takes(|screen| screen.click("asks-allow"), &[]);
    shown.takes(|screen| screen.click("asks-deny"), &[]);
    shown.takes(|screen| screen.key("Ctrl+Enter"), &[]);
    let busy =
      |screen: &mut Screen, part: &str| screen.said(&format!("asks-{part}"), "a11y_busy").as_deref() == Some("true");
    assert_eq!(busy(&mut shown.screen, "deny"), answering == Press::Deny);
    assert_eq!(busy(&mut shown.screen, "allow"), answering != Press::Deny);
    let why = "The runner, which does the work, has stopped.";
    shown.change(|asks| (asks.answering, asks.refused) = (None, Some(why.to_owned())));
    assert!(shown.screen.text("asks").ends_with(why));
    shown.takes(|screen| screen.click("asks-allow"), &[(1, Press::Allow)]);
    shown.takes(|screen| screen.click("asks-deny"), &[(1, Press::Deny)]);
  }
}

#[test]
fn approval_renders_only_what_changes() {
  let mut shown = row((720, 480), [code("Run", numbered(300))]);
  shown.screen.click("asks-more-0");
  shown.screen.settle();
  let renders = shown.screen.renders(|screen| screen.scroll("asks-body", 90.0));
  assert_eq!(renders.keys().copied().collect::<Vec<_>>(), ["Rest"], "{renders:?}");
  let same = shown.asks.get_untracked();
  let renders = shown.screen.renders(|_| shown.asks.set(same));
  assert!(!renders.contains_key("Asking"), "{renders:?}");
}

#[test]
fn approval_builds_once_when_another_unfolded_command_replaces_it() {
  let mut shown = row((720, 480), [code("Run", numbered(300))]);
  shown.screen.click("asks-more-0");
  shown.screen.settle();
  let wrapped = format!(
    "{}\n{}\n{}\n{}",
    "a".repeat(600),
    "b".repeat(600),
    "c".repeat(600),
    "d".repeat(600)
  );
  let wants: Arc<[Want]> = [code("Run", wrapped)].into();
  let renders = shown.screen.renders(|_| {
    shown.asks.update(|asks| {
      asks.number = 2;
      asks.wants = wants.clone();
    });
  });
  assert_eq!(renders.get("Asking").copied().unwrap_or_default(), 1, "{renders:?}");
  assert_eq!(shown.screen.label("asks-more-0"), "Show 1 more line");
  assert_eq!(shown.screen.bounds("asks").height, 240.0);
}

#[test]
fn approval_follows_the_theme() {
  let left_out = Want {
    left_out_bytes: Some(90_000),
    lines: Some(Lines { added: 3, removed: 1 }),
    ..edit("src/import/csv.rs").beside("in ferry-times")
  };
  let words = want("Asks", About::Words("the server for its tools".to_owned()));
  let mut shown = row((760, 900), [code("Run", CHECKS), left_out, words]);
  shown.change(|asks| asks.asked_by = Some("Explore".to_owned()));
  Paper(shown.screen).follows_the_theme();
}

#[test]
fn approval_of_a_message_to_another_chat_shows_it_whole_and_leads_there() {
  let warns = "That chat works in Autopilot and may do more than this one, so each message asks you.";
  for (warns, width) in [(None, 760), (Some(warns), 760), (Some(warns), 400)] {
    let message = want(
      "Write to",
      About::MessageTo {
        to: "Winter timetable".to_owned(),
        leads: true,
        words: "Is the feed done?\nTell me.".to_owned(),
        warns: warns.map(str::to_owned),
      },
    );
    let mut shown = row((width, 900), [message]);
    let said = shown.screen.text("asks").replace('\n', " ");
    assert!(
      said.contains("Winter timetable") && said.contains("Is the feed done? Tell me."),
      "{said}"
    );
    assert_eq!(
      warns.is_some_and(|warns| said.contains(warns)),
      warns.is_some(),
      "{said}"
    );
    assert_eq!(shown.screen.sticks_out_of("asks"), Vec::<String>::new());
    shown.takes(
      |screen| screen.click_text("Winter timetable"),
      &[(1, Press::Link { want: 0 })],
    );
  }
}
