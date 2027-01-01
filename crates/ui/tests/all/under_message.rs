use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use lurq::app::theme::MotionDuration;
use lurq::components::{Button, Column, Row};
use lurq::core::Signal;
use lurq::layout::quad::{Quad, QuadContent};
use lurq::node::Element;
use simpleharness_link::changes::Lines;
use simpleharness_link::settings::Theme;
use simpleharness_ui::screen::{now, time};
use simpleharness_ui::theme::{NOT_NOW, Shade};
use simpleharness_ui::under_message::{Act, LEFT_OF_WORDS, Runs, Shows, Sum, Under, UnderMessage};

use crate::drawn::{THEMES, ground, symbols};
use crate::support::Screen;

const REST: Duration = Duration::from_secs(1);
const SECOND: u64 = 1000;
const MINUTE: u64 = 60 * SECOND;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;
const COPY: &str = "\u{e09e}";
const CHECK: &str = "\u{e06c}";
const SAYS: &str = "Copy your message: Run the tests.";

fn copies() -> Act {
  Act::Copies {
    label_read_out: SAYS.into(),
    text: "Run the\ntests.".into(),
  }
}

fn under(id: &str, under: Under, at: u64, acts: Vec<Act>) -> UnderMessage {
  UnderMessage {
    id: id.into(),
    under,
    at,
    acts,
    sum: None,
    shows: Shows::Always,
    from: None,
  }
}

fn page(rows: impl Fn() -> Vec<UnderMessage> + Send + Sync + 'static) -> Screen {
  in_theme(Theme::Dark, rows)
}

fn in_theme(theme: Theme, rows: impl Fn() -> Vec<UnderMessage> + Send + Sync + 'static) -> Screen {
  Screen::in_theme(theme, (500, 300), move |_| {
    let rows = rows().into_iter().map(Element::from);
    Column::new()
      .padding(40.0)
      .width(480.0)
      .spacing(16.0)
      .with_children(rows.collect::<Vec<_>>())
      .into()
  })
}

fn said_of(at: u64) -> String {
  page(move || vec![under("row", Under::Reply, at, Vec::new())]).text("row-when")
}

#[test]
fn under_message_says_how_long_ago_it_was_and_after_a_week_the_day() {
  for (past, says) in [
    (0, "just now"),
    (MINUTE - 1, "just now"),
    (MINUTE, "1 minute ago"),
    (2 * MINUTE - 1, "1 minute ago"),
    (3 * MINUTE, "3 minutes ago"),
    (HOUR - 1, "59 minutes ago"),
    (HOUR, "1 hour ago"),
    (5 * HOUR, "5 hours ago"),
    (DAY - 1, "23 hours ago"),
    (DAY, "1 day ago"),
    (7 * DAY - 1, "6 days ago"),
    (7 * DAY, "5 March"),
  ] {
    assert_eq!(said_of(now() - past), says, "{past}");
  }
  assert_eq!(said_of(time("2026-01-01 00:00")), "1 January");
  assert_eq!(said_of(time("2025-12-31 23:59")), "31 December 2025");
  assert_eq!(said_of(now() + HOUR), "just now", "the clock of the runner is ahead");
}

#[test]
fn under_message_says_the_day_and_the_time_of_day_in_its_tip() {
  for (at, says) in [
    ("2026-03-12 14:19", "Thursday, 12 March 2026, 14:19"),
    ("2026-03-09 00:05", "Monday, 9 March 2026, 00:05"),
    ("2025-12-21 23:59", "Sunday, 21 December 2025, 23:59"),
  ] {
    let mut screen = page(move || vec![under("row", Under::Reply, time(at), Vec::new())]);
    assert!(!screen.shows(says));
    screen.hover("row-when");
    screen.wait(REST);
    assert!(screen.shows(says), "{}", screen.texts());
  }
}

#[test]
fn under_message_goes_on_by_the_minute_and_renders_only_what_says_something_else() {
  let mut screen = page(|| {
    let rows = [("new", 0), ("hours", 5 * HOUR + 10 * MINUTE), ("date", 30 * DAY)];
    rows
      .map(|(id, past)| under(id, Under::YourMessage, now() - past, vec![copies()]))
      .into()
  });
  let minute = |screen: &mut Screen| {
    screen.renders(|screen| {
      screen.backstage.wait(Duration::from_millis(MINUTE));
      screen.settle();
    })
  };
  let rendered = minute(&mut screen);
  assert_eq!(rendered.get("When"), Some(&1), "{rendered:?}");
  assert_eq!(rendered.get("CopyButton"), None, "{rendered:?}");
  let says = |screen: &Screen| ["new", "hours", "date"].map(|id| screen.text(&format!("{id}-when")));
  assert_eq!(says(&screen), ["1 minute ago", "5 hours ago", "10 February"]);
  for _ in 2..=50 {
    minute(&mut screen);
  }
  assert_eq!(says(&screen), ["50 minutes ago", "6 hours ago", "10 February"]);

  let mut screen = page(|| vec![under("date", Under::Reply, now() - 30 * DAY, vec![copies()])]);
  let rendered = minute(&mut screen);
  assert!(rendered.is_empty(), "{rendered:?}");
}

#[test]
fn under_message_takes_another_time() {
  let at = Signal::new(now());
  let takes = at.clone();
  let mut screen = Screen::of((500, 200), move |_| {
    under("row", Under::Reply, takes.get(), vec![copies()]).into()
  });
  assert_eq!(screen.text("row-when"), "just now");
  at.set(now() - 2 * HOUR);
  screen.settle();
  assert_eq!(screen.text("row-when"), "2 hours ago");
}

#[test]
fn under_message_stands_as_drawn() {
  for theme in THEMES {
    let mut screen = in_theme(theme, || {
      vec![
        under("yours", Under::YourMessage, now(), vec![copies()]),
        under("reply", Under::Reply, now(), vec![copies()]),
        under("silent", Under::Reply, now(), Vec::new()),
        under("pictures", Under::YourMessage, now(), Vec::new()),
      ]
    });
    screen.hold_still();
    for (id, last) in [
      ("yours", "yours-copy"),
      ("reply", "reply-when"),
      ("silent", "silent-when"),
      ("pictures", "pictures-when"),
    ] {
      let (row, last) = (screen.bounds(id), screen.bounds(last));
      assert_eq!((row.x, row.height), (40.0, 24.0), "{id}");
      assert_eq!(row.x + row.width, last.x + last.width, "{id} is no wider than it needs");
    }
    let (copy, when) = (screen.bounds("yours-copy"), screen.bounds("yours-when"));
    assert_eq!((when.x, copy.width, copy.height), (40.0, 24.0, 24.0));
    assert_eq!(when.x + when.width, copy.x - 6.0);
    let (copy, when) = (screen.bounds("reply-copy"), screen.bounds("reply-when"));
    assert_eq!((copy.x, when.x), (40.0, 70.0));
    let copies = symbols(&mut screen, "reply")[0];
    assert_eq!((copies.left, copies.size), (LEFT_OF_WORDS, 14.0));
    assert_eq!((copies.color, copies.opacity), (Shade::Soft.value(theme), 1.0));
    assert_eq!(screen.bounds("silent-when").x, 40.0 + LEFT_OF_WORDS);
    assert_eq!(screen.bounds("pictures-when").x, 40.0);

    assert_eq!(ground(&mut screen, "reply-copy"), None);
    screen.hover("reply-copy");
    screen.rest();
    let pointed = ground(&mut screen, "reply-copy").expect("it is marked under the pointer");
    assert_eq!((pointed.color, pointed.corner), (Shade::Raised2.value(theme), 6.0));
    assert_eq!(symbols(&mut screen, "reply-copy")[0].color, Shade::Text.value(theme));
  }
}

#[test]
fn under_message_has_the_sum_of_the_turn_beside_the_buttons_as_long_as_there_is_room() {
  let width = Signal::new(400.0);
  let wide = width.clone();
  let mut screen = Screen::of((500, 300), move |_| {
    let summed = |id: &str, lines| UnderMessage {
      sum: Some(Sum {
        steps: 15,
        lines,
        after: 99 * SECOND,
      }),
      ..under(id, Under::Reply, now(), vec![copies()])
    };
    let changed = Lines { added: 41, removed: 8 };
    Column::new()
      .width(wide.get())
      .spacing(16.0)
      .child(Row::new().child(summed("changed", Some(changed))))
      .child(Row::new().child(summed("read", None)))
      .into()
  });
  screen.settle();
  let says = |screen: &Screen, id: &str| screen.text(id).split_whitespace().collect::<Vec<_>>().join(" ");
  assert_eq!(says(&screen, "changed-sum"), "15 steps +41 −8 1 min 39 s");
  assert_eq!(says(&screen, "read-sum"), "15 steps 1 min 39 s");
  let (when, sum) = (screen.bounds("changed-when"), screen.bounds("changed-sum"));
  assert!(when.x + when.width < sum.x);
  screen.picture("under-message-sum");

  width.set(150.0);
  screen.settle();
  assert_eq!(screen.bounds("changed-sum").width, 0.0);
  assert_eq!(screen.bounds("changed-copy").width, 24.0);
}

#[test]
fn under_message_copies_and_says_so() {
  let mut screen = page(|| vec![under("row", Under::YourMessage, now(), vec![copies()])]);
  assert_eq!(screen.label("row-copy"), SAYS);
  screen.hover("row-copy");
  screen.wait(REST);
  assert!(screen.shows("Copy"), "its tip is short: {}", screen.texts());
  let (tip, button) = (tip(&screen, "Copy"), screen.bounds("row-copy"));
  assert!(tip >= button.y + button.height, "it leaves the message above it free");

  assert!(screen.text("row-copy").contains(COPY));
  screen.click("row-copy");
  assert_eq!(screen.copied().as_deref(), Some("Run the\ntests."));
  assert_eq!(screen.label("row-copy"), "Copied");
  assert!(screen.text("row-copy").contains(CHECK));
  screen.wait(Duration::from_secs(2));
  assert_eq!(screen.label("row-copy"), SAYS);
}

fn tip(screen: &Screen, says: &str) -> f32 {
  let is_it = |quad: &&Quad| matches!(&quad.content, QuadContent::Text { text, .. } if &**text == says);
  screen.painted().iter().find(is_it).expect("the tip is there").y
}

fn waits(is_shown: &Signal<bool>) -> Screen {
  let is_shown = is_shown.clone();
  let mut screen = Screen::of((500, 200), move |_| {
    let row = UnderMessage {
      shows: if is_shown.get() {
        Shows::Always
      } else {
        Shows::WithThePointer
      },
      ..under("row", Under::Reply, now(), vec![copies()])
    };
    let before = Button::new("Before").id("before").tab_index(0);
    Column::new()
      .padding(40.0)
      .spacing(40.0)
      .child(before)
      .child(row)
      .into()
  });
  screen.hold_still();
  screen.click("before");
  screen
}

type Does = Box<dyn Fn(&mut Screen)>;

fn ways(is_shown: &Signal<bool>) -> [(&'static str, Does, Does); 3] {
  let sets = |to: bool| -> Does {
    let is_shown = is_shown.clone();
    Box::new(move |screen: &mut Screen| {
      is_shown.set(to);
      screen.settle();
    })
  };
  [
    (
      "the pointer",
      Box::new(|screen| screen.hover("row-when")),
      Box::new(|screen| screen.hover("before")),
    ),
    (
      "the focus",
      Box::new(|screen| screen.key("Tab")),
      Box::new(|screen| screen.key("Shift+Tab")),
    ),
    ("what holds it", sets(true), sets(false)),
  ]
}

#[test]
fn under_message_fades_in_and_out_and_turns_around_where_it_is() {
  let is_shown = Signal::new(false);
  for (what, comes, goes) in ways(&is_shown) {
    let mut screen = waits(&is_shown);
    let (whole, stands) = (screen.lasts(MotionDuration::Base), screen.bounds("row-copy"));
    let mut moves = |does: &dyn Fn(&mut Screen), for_so_long: Duration| {
      does(&mut screen);
      let renders = screen.renders(|screen| screen.after(for_so_long));
      assert!(renders.is_empty(), "{what}: {renders:?}");
      screen.seen("row")
    };
    assert_eq!(moves(&|_| {}, whole), 0.0, "{what}");
    assert_eq!(moves(&*comes, Duration::ZERO), 0.0, "{what}");
    let half = moves(&|_| {}, whole / 2);
    assert!(0.0 < half && half < 1.0, "{what}: {half}");
    assert_eq!(moves(&|_| {}, whole / 2), 1.0, "{what}");

    let left = moves(&*goes, whole / 2);
    assert!(0.0 < left && left < 1.0, "{what}: {left}");
    let turns = moves(&*comes, Duration::ZERO);
    assert!((turns - left).abs() < 0.01, "{what}: from {left} to {turns}");
    let back = moves(&|_| {}, whole / 2);
    assert!(left < back && back < 1.0, "{what}: from {left} to {back}");
    assert_eq!(moves(&|_| {}, whole / 2), 1.0, "{what}");
    assert_eq!(moves(&*goes, whole), 0.0, "{what}");
    assert_eq!(screen.bounds("row-copy"), stands, "{what}");
  }
}

#[test]
fn under_message_is_there_and_gone_at_once_with_reduced_motion() {
  let is_shown = Signal::new(false);
  for (what, comes, goes) in ways(&is_shown) {
    let mut screen = waits(&is_shown);
    screen.reduce_motion();
    comes(&mut screen);
    assert_eq!(screen.seen("row"), 1.0, "{what}");
    goes(&mut screen);
    assert_eq!(screen.seen("row"), 0.0, "{what}");
  }
}

#[test]
fn under_message_that_is_not_shown_is_reached_by_tab_and_read_out() {
  let mut screen = waits(&Signal::new(false));
  assert_eq!(screen.label("row-copy"), SAYS);
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("row-copy"));
  screen.key("Enter");
  assert_eq!(screen.copied().as_deref(), Some("Run the\ntests."));
}

#[test]
fn under_message_takes_a_further_button_and_one_that_cannot_be_pressed_now() {
  let (pressed, not_now) = (Arc::new(AtomicUsize::new(0)), Signal::new(false));
  let edits: Arc<dyn Fn() + Send + Sync> = {
    let pressed = pressed.clone();
    Arc::new(move || _ = pressed.fetch_add(1, Ordering::Relaxed))
  };
  let refused = not_now.clone();
  let mut screen = Screen::of((500, 200), move |_| {
    let edits = Act::Runs(Runs {
      id: "edit",
      symbol: "pencil",
      label: "Edit and send again".into(),
      label_read_out: "Edit your message: Run the tests.".into(),
      why_not_now: refused.get().then(|| "Stop the agent first".into()),
      on_press: edits.clone(),
    });
    let row = under("row", Under::YourMessage, now(), vec![edits, copies()]);
    Column::new().padding(40.0).width(480.0).child(row).into()
  });
  let (edit, copy) = (screen.bounds("row-edit"), screen.bounds("row-copy"));
  assert_eq!((copy.x - edit.x, edit.width), (26.0, 24.0));
  assert_eq!(screen.label("row-edit"), "Edit your message: Run the tests.");
  screen.hover("row-edit");
  screen.wait(REST);
  assert!(screen.shows("Edit and send again"), "{}", screen.texts());
  screen.click("row-edit");
  assert_eq!(pressed.load(Ordering::Relaxed), 1);

  screen.leave();
  not_now.set(true);
  screen.settle();
  assert_eq!(symbols(&mut screen, "row-edit")[0].opacity, NOT_NOW);
  screen.hover("row-edit");
  screen.wait(REST);
  assert!(screen.shows("Stop the agent first") && !screen.shows("Edit and send again"));
  let (x, y) = edit.center();
  screen.click_at(x, y, lurq::app::events::MouseButton::Left, 1);
  assert_eq!(pressed.load(Ordering::Relaxed), 1);
}

#[test]
fn under_message_has_its_picture() {
  let mut screen = page(|| {
    vec![
      under("yours", Under::YourMessage, now() - 3 * MINUTE, vec![copies()]),
      under("reply", Under::Reply, now(), vec![copies()]),
    ]
  });
  screen.hover("reply-copy");
  screen.wait(REST);
  screen.picture("under-message");
}
