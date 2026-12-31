use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::app::events::MouseButton;
use lurq::components::{Column, Row};
use lurq::core::Signal;
use simpleharness_link::changes::{How, Lines};
use simpleharness_ui::code;
use simpleharness_ui::pane::{
  File, GoesOn, Heading, Helper, Item, List, NotApplied, Pane, Picked, Pin, Press, Stands, Task, halves, nothing, pane,
};
use simpleharness_ui::presses::{DOUBLE, TO_SEE_IT};
use simpleharness_ui::screen::now;
use simpleharness_ui::step::State;

use crate::support::Screen;

const REST: Duration = Duration::from_millis(600);
const WIDE: u32 = 520;

type Taken<T> = Arc<Mutex<Vec<T>>>;
type Way = fn(&mut Screen);

fn keeps<T: Send + 'static>() -> (Taken<T>, Arc<dyn Fn(T) + Send + Sync>) {
  let all: Taken<T> = Arc::default();
  let adds = all.clone();
  (all, Arc::new(move |what| adds.lock().unwrap().push(what)))
}

fn take<T>(taken: &Taken<T>) -> Vec<T> {
  std::mem::take(&mut taken.lock().unwrap())
}

fn heading(on_press: Arc<dyn Fn(Press) + Send + Sync>) -> Heading {
  Heading {
    id: "changes".into(),
    title: "Changes".to_owned(),
    note: Some("2 files".to_owned()),
    lines: None,
    adds: None,
    pin: Pin::Off,
    is_large: false,
    on_press,
  }
}

fn file(path: &str) -> File {
  File {
    path: path.into(),
    from: None,
    how: How::Changed,
    lines: Some(Lines { added: 3, removed: 2 }),
    applied_by: Some("Claude Code".into()),
    instead_of_folder: None,
  }
}

fn files(many: usize) -> Arc<[File]> {
  (1..=many).map(|number| file(&format!("src/file{number}.rs"))).collect()
}

fn helper(number: u32, stands: Stands) -> Helper {
  Helper {
    number,
    name: format!("tests {number}").into(),
    agent: "DeepSeek".into(),
    worktree: None,
    lines: None,
    stands,
    goes_on: GoesOn::No,
    awaits_answer: false,
  }
}

fn list<T: Item>(items: impl Into<Arc<[T]>>, chosen: Option<T::Key>) -> List<T> {
  List {
    id: "row".into(),
    label: "Changed files".into(),
    items: items.into(),
    chosen,
    is_whole: false,
    on_press: Arc::new(|_| {}),
  }
}

/// Without the symbols, which are letters of a font of their own.
fn says(screen: &Screen, id: &str) -> String {
  let is_symbol = |char| ('\u{e000}'..='\u{f8ff}').contains(&char);
  let text = screen.text(id).replace(is_symbol, "");
  text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[track_caller]
fn rendered(renders: &BTreeMap<&'static str, usize>, expected: &[(&str, usize)]) {
  let renders: Vec<_> = renders.iter().map(|(name, times)| (*name, *times)).collect();
  assert_eq!(renders, expected);
}

/// So that a press counts from the start.
fn in_a_pane<T: Item>(height: u32, draws: impl Fn() -> List<T> + Send + Sync + 'static) -> Screen {
  let mut screen = Screen::of((WIDE, height), move |_| {
    pane(heading(Arc::new(|_| {})))
      .list(draws())
      .below(Row::new().id("below").height(4000.0))
      .into()
  });
  screen.wait(TO_SEE_IT);
  screen
}

#[test]
fn pane_has_the_measures_of_the_drawing() {
  let mut screen = in_a_pane(848, || list(files(14), Some("src/file1.rs".into())));
  let of = |screen: &mut Screen, id: &str| {
    let bounds = screen.bounds(id);
    (bounds.x, bounds.y, bounds.width, bounds.height)
  };
  assert_eq!(of(&mut screen, "close-changes"), (484.0, 8.0, 28.0, 28.0));
  assert_eq!(of(&mut screen, "enlarge-changes"), (454.0, 8.0, 28.0, 28.0));
  assert_eq!(of(&mut screen, "pin-changes"), (424.0, 8.0, 28.0, 28.0));
  assert_eq!(of(&mut screen, "row-src/file1.rs"), (8.0, 44.0, 504.0, 36.0));
  assert_eq!(of(&mut screen, "row-src/file2.rs"), (8.0, 82.0, 504.0, 36.0));
  let more = screen.bounds("more-row");
  assert_eq!(more.center().1, 44.0 + 6.0 * 38.0 + 18.0);
  assert_eq!(of(&mut screen, "below").1, 44.0 + 6.0 * 38.0 + 36.0 + 8.0);
}

#[test]
fn pane_heading_says_what_was_pressed() {
  let (taken, on_press) = keeps();
  let mut screen = Screen::of((WIDE, 200), move |_| {
    pane(heading(on_press.clone())).empty("No changes yet").into()
  });
  assert!(screen.shows("No changes yet"));
  for (id, press) in [
    ("pin-changes", Press::Pin),
    ("enlarge-changes", Press::Enlarge),
    ("close-changes", Press::Close),
  ] {
    screen.click(id);
    screen.key("Enter");
    screen.key("Space");
    assert_eq!(screen.focus().as_deref(), Some(id));
    assert_eq!(take(&taken), [press; 3], "{id}");
    screen.key("Tab");
  }
}

#[test]
fn pane_heading_shows_how_the_pane_stands() {
  let (taken, on_press) = keeps();
  let pin = Signal::new((Pin::Off, false));
  let mut screen = {
    let pin = pin.clone();
    Screen::of((WIDE, 200), move |_| {
      let (pin, is_large) = pin.get();
      Heading {
        pin,
        is_large,
        ..heading(on_press.clone())
      }
      .into()
    })
  };
  assert_eq!(screen.label("pin-changes"), "Keep open");
  assert_eq!(screen.label("enlarge-changes"), "Make larger");
  pin.set((Pin::On, true));
  screen.settle();
  assert_eq!(screen.label("pin-changes"), "No longer keep open");
  assert_eq!(screen.label("enlarge-changes"), "Make smaller");
  screen.hover("pin-changes");
  screen.wait(REST);
  assert!(screen.shows("No longer keep open"));
  pin.set((Pin::NotNow, true));
  screen.settle();
  screen.click("pin-changes");
  assert_eq!(take(&taken), []);
  screen.click("enlarge-changes");
  assert_eq!(take(&taken), [Press::Enlarge]);
}

#[test]
fn pane_heading_cuts_its_names_and_no_button() {
  let long = Heading {
    title: "departures_and_arrivals_".repeat(11),
    note: Some("src/import/operators/".repeat(12)),
    lines: Some(Lines {
      added: 12_412,
      removed: 9_096,
    }),
    ..heading(Arc::new(|_| {}))
  };
  for wide in [WIDE, 280] {
    let long = long.clone();
    let mut screen = Screen::of((wide, 200), move |_| {
      Column::new().id("heading").child(long.clone()).into()
    });
    let out = screen.sticks_out_of("heading");
    assert!(out.is_empty(), "{out:#?}");
    for (id, from_the_right) in [
      ("pin-changes", 96.0),
      ("enlarge-changes", 66.0),
      ("close-changes", 36.0),
    ] {
      let bounds = screen.bounds(id);
      assert_eq!((bounds.width, bounds.height), (28.0, 28.0), "{id} in {wide}");
      assert_eq!(bounds.x, wide as f32 - from_the_right, "{id} in {wide}");
    }
  }
}

#[test]
fn pane_list_says_what_was_pressed() {
  let (taken, on_press) = keeps::<Picked<u32>>();
  let states = [
    Stands::Works { since: now() - 48_000 },
    Stands::Failed,
    Stands::StoppedByYou,
    Stands::Done { after: Some(125_000) },
  ];
  let helpers: Vec<_> = (1..).zip(states).map(|(number, state)| helper(number, state)).collect();
  let mut screen = in_a_pane(600, move || List {
    on_press: on_press.clone(),
    ..list(helpers.clone(), Some(1))
  });
  assert_eq!(says(&screen, "row-1"), "tests 1 · DeepSeek 48 s Stop");
  assert_eq!(says(&screen, "row-2"), "tests 2 · DeepSeek failed");
  assert_eq!(says(&screen, "row-3"), "tests 3 · DeepSeek stopped by you");
  assert_eq!(says(&screen, "row-4"), "tests 4 · DeepSeek done");
  assert_eq!(screen.said("row-1", "a11y_selected").as_deref(), Some("true"));
  assert_eq!(screen.said("row-2", "a11y_selected"), None);
  screen.click("row-2");
  assert_eq!(take(&taken), [Picked::Chosen(2)]);
  screen.click("stop-row-1");
  assert_eq!(take(&taken), [Picked::Stop(1)]);
  screen.key("Enter");
  assert_eq!(take(&taken), [Picked::Stop(1)]);
  screen.key("Shift+Tab");
  assert_eq!(screen.focus().as_deref(), Some("row-1"));
  screen.key("Space");
  assert_eq!(take(&taken), [Picked::Chosen(1)]);
  screen.key("Tab");
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("row-2"));
}

#[test]
fn pane_list_says_how_each_helper_stands_and_what_can_be_done() {
  let (taken, on_press) = keeps::<Picked<u32>>();
  let begun = now();
  let states = [
    (Stands::WaitsForYou, GoesOn::No, "+38 −12 waits for you Stop"),
    (
      Stands::AtLimit {
        until: Some("until 16:00".into()),
      },
      GoesOn::AsBefore,
      "+38 −12 at its limit until 16:00 Go on",
    ),
    (
      Stands::AtLimit { until: None },
      GoesOn::WithAccount("Work\u{202e}".into()),
      "+38 −12 at its limit Go on with Work\\u{202E}",
    ),
    (Stands::WasAtLimit, GoesOn::AsBefore, "+38 −12 was at its limit Go on"),
    (Stands::MakesWorktree, GoesOn::No, "+38 −12 making its worktree Stop"),
    (
      Stands::WaitsForPlace,
      GoesOn::No,
      "+38 −12 starts when another is done Stop",
    ),
    (Stands::BrokeOff, GoesOn::AsBefore, "+38 −12 broke off Go on"),
    (
      Stands::StoppedBy("Claude Code".into()),
      GoesOn::AsBefore,
      "+38 −12 stopped by Claude Code Go on",
    ),
    (Stands::StoppedWithTheTurn, GoesOn::No, "+38 −12 stopped with the turn"),
    (
      Stands::Works {
        since: begun - 6 * 60_000 - 5000,
      },
      GoesOn::No,
      "+38 −12 6 min Stop",
    ),
  ];
  for (stands, goes_on, expected) in states {
    let shown = Helper {
      lines: Some(Lines { added: 38, removed: 12 }),
      goes_on,
      ..helper(1, stands)
    };
    let on_press = on_press.clone();
    let mut screen = in_a_pane(600, move || List {
      on_press: on_press.clone(),
      ..list([shown.clone()], None)
    });
    assert_eq!(says(&screen, "row-1"), format!("tests 1 · DeepSeek {expected}"));
    let expected_press = match expected {
      _ if expected.contains("Go on") => Some(("go-on-row-1", Picked::GoOn(1))),
      _ if expected.ends_with("Stop") => Some(("stop-row-1", Picked::Stop(1))),
      _ => None,
    };
    if let Some((button, picked)) = expected_press {
      screen.click(button);
      assert_eq!(take(&taken), [picked]);
    }
  }
}

#[test]
fn pane_list_cuts_a_long_name_and_never_a_number() {
  for width in [480, WIDE] {
    let shown = Helper {
      name: "a review of every departure between the islands ".repeat(4).into(),
      lines: Some(Lines {
        added: 12_345,
        removed: 6_789,
      }),
      goes_on: GoesOn::WithAccount("Northwind client with a very long name".into()),
      ..helper(
        1,
        Stands::AtLimit {
          until: Some("until 16:00".into()),
        },
      )
    };
    let mut screen = Screen::of((width, 300), move |_| {
      pane(heading(Arc::new(|_| {}))).list(list([shown.clone()], None)).into()
    });
    screen.settle();
    assert!(says(&screen, "row-1").contains("+12,345 −6,789 at its limit until 16:00"));
    assert_eq!(screen.sticks_out_of("row-1"), [""; 0], "at {width}");
    screen.picture(&format!("pane-long-helper-{width}"));
  }
}

#[test]
fn pane_list_hears_no_press_for_an_account_that_nobody_has_read() {
  let (taken, on_press) = keeps::<Picked<u32>>();
  let goes_on = Signal::new(GoesOn::AsBefore);
  let mut screen = {
    let goes_on = goes_on.clone();
    in_a_pane(600, move || {
      let shown = Helper {
        goes_on: goes_on.get(),
        ..helper(1, Stands::AtLimit { until: None })
      };
      List {
        on_press: on_press.clone(),
        ..list([shown], None)
      }
    })
  };
  screen.wait(DOUBLE * 2);
  goes_on.set(GoesOn::WithAccount("Personal".into()));
  screen.turn();
  assert!(says(&screen, "row-1").ends_with("Go on with Personal"));
  screen.pressed_before(DOUBLE, |screen| screen.click("go-on-row-1"));
  assert_eq!(take(&taken), []);
  screen.wait(TO_SEE_IT);
  screen.click("go-on-row-1");
  assert_eq!(take(&taken), [Picked::GoOn(1)]);
}

#[test]
fn pane_list_can_be_walked_with_the_arrows() {
  let helpers: Vec<_> = (1..=3)
    .map(|number| helper(number, Stands::Works { since: now() }))
    .collect();
  let mut screen = in_a_pane(600, move || list(helpers.clone(), Some(1)));
  while screen.focus().as_deref() != Some("row-1") {
    screen.key("Tab");
  }
  for (key, id) in [("Down", "row-2"), ("Down", "row-3"), ("Up", "row-2")] {
    screen.key(key);
    assert_eq!(screen.focus().as_deref(), Some(id));
  }
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("stop-row-2"));
}

#[test]
fn pane_list_begins_at_the_left_behind_an_agent_from_right_to_left() {
  let ada = Helper {
    agent: "המודל של עדה".into(),
    ..helper(1, Stands::Done { after: None })
  };
  let screen = in_a_pane(600, move || list([ada.clone()], None));
  assert_eq!(says(&screen, "row-1"), "tests 1 · \u{200e}המודל של עדה done");
}

#[test]
fn pane_list_is_busy_while_one_is_stopped() {
  let (taken, on_press) = keeps::<Picked<u32>>();
  let is_stopping = Signal::new(false);
  let mut screen = {
    let (is_stopping, begun) = (is_stopping.clone(), now());
    in_a_pane(600, move || {
      let task = Task {
        id: 7,
        command: "cargo run -- serve".into(),
        agent: "Codex".into(),
        says: None,
        state: State::Running { since: begun },
        has_left_programs: true,
        is_stopping: is_stopping.get(),
      };
      List {
        on_press: on_press.clone(),
        ..list([task], None)
      }
    })
  };
  assert_eq!(
    says(&screen, "row-7"),
    "cargo run -- serve · Codex Programs still run Stop"
  );
  let before = screen.bounds("stop-row-7");
  is_stopping.set(true);
  screen.settle();
  assert_eq!(screen.said("stop-row-7", "a11y_busy").as_deref(), Some("true"));
  let busy = screen.bounds("stop-row-7");
  assert_eq!((before.x, before.width), (busy.x, busy.width), "nothing moves");
  screen.click("stop-row-7");
  assert_eq!(take(&taken), [], "neither the button nor its row");
}

#[test]
fn pane_list_keeps_the_focus_when_stop_goes() {
  let (taken, on_press) = keeps::<Picked<u32>>();
  let works = Stands::Works { since: now() };
  let shown = Signal::new((works.clone(), true));
  let mut screen = {
    let shown = shown.clone();
    Screen::of((WIDE, 200), move |_| {
      let (stands, can_be_stopped) = shown.get();
      let helpers = List {
        on_press: on_press.clone(),
        ..list([helper(1, stands)], None)
      };
      helpers.stops(can_be_stopped, Arc::default())
    })
  };
  screen.wait(TO_SEE_IT);
  let comes = |screen: &mut Screen, now: (Stands, bool)| {
    shown.set((works.clone(), true));
    screen.settle();
    while screen.focus().as_deref() != Some("stop-row-1") {
      screen.key("Tab");
    }
    shown.set(now.clone());
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("row-1"), "{now:?}");
    screen.key("Enter");
    assert_eq!(take(&taken), [Picked::Chosen(1)], "{now:?}");
  };
  comes(&mut screen, (works.clone(), false));
  screen.key("Tab");
  assert_ne!(screen.focus().as_deref(), Some("stop-row-1"));
  screen.picture("pane-cannot-stop-now");
  screen.click("stop-row-1");
  assert_eq!(take(&taken), [], "neither the button nor its row");
  comes(&mut screen, (Stands::StoppedByYou, true));
  assert!(!screen.is_there("stop-row-1"));
}

#[test]
fn pane_list_moves_no_row_while_somebody_is_in_it() {
  let (taken, on_press) = keeps::<Picked<u32>>();
  let works = || Stands::Works { since: now() };
  let over = || Stands::StoppedByYou;
  let shown = Signal::new(Vec::new());
  let mut screen = {
    let shown = shown.clone();
    in_a_pane(600, move || {
      let helpers = shown.get().into_iter().map(|(number, stands)| helper(number, stands));
      List {
        on_press: on_press.clone(),
        ..list(helpers.collect::<Vec<_>>(), None)
      }
    })
  };
  let shows = |screen: &mut Screen, now: &[(u32, Stands)]| {
    shown.set(now.to_vec());
    screen.settle();
  };
  let stop = |screen: &mut Screen| screen.bounds("stop-row-1").center();
  let presses = |screen: &mut Screen, (x, y)| screen.click_at(x, y, MouseButton::Left, 1);

  shows(&mut screen, &[(1, works()), (2, works())]);
  screen.wait(TO_SEE_IT);
  let at = stop(&mut screen);
  presses(&mut screen, at);
  shows(&mut screen, &[(2, works()), (3, works()), (1, over())]);
  assert_eq!(
    screen.ids("row-"),
    ["row-1", "row-2", "row-3"],
    "what is new comes last"
  );
  screen.wait(DOUBLE);
  presses(&mut screen, at);
  assert_eq!(
    take(&taken),
    [Picked::Stop(1), Picked::Chosen(1)],
    "and not the other one"
  );
  shows(&mut screen, &[(3, works()), (1, over())]);
  assert_eq!(screen.ids("row-"), ["row-1", "row-3"]);
  screen.hover("close-changes");
  assert_eq!(screen.ids("row-"), ["row-3", "row-1"]);
  screen.hover("row-1");
  assert_eq!(screen.ids("row-"), ["row-3", "row-1"]);
}

/// Three helpers, of whom the first one ends, so that the next one stands in its place.
struct Moves {
  screen: Screen,
  helpers: Signal<Vec<Helper>>,
  taken: Taken<Picked<u32>>,
}

impl Moves {
  fn new(first: Helper) -> Self {
    let (taken, on_press) = keeps::<Picked<u32>>();
    let helpers = Signal::new(vec![first, works(2), works(3)]);
    let screen = {
      let helpers = helpers.clone();
      in_a_pane(600, move || List {
        on_press: on_press.clone(),
        ..list(helpers.get(), None)
      })
    };
    let mut own = Self { screen, helpers, taken };
    own.screen.settle();
    own
  }

  fn shows(&mut self, helpers: Vec<Helper>) {
    self.helpers.set(helpers);
    self.screen.settle();
  }

  fn first_ends(&mut self) {
    self.shows(vec![works(2), works(3), helper(1, Stands::Done { after: None })]);
    assert_eq!(self.screen.ids("row-"), ["row-2", "row-3", "row-1"]);
  }

  fn takes(&mut self, way: impl FnOnce(&mut Screen), expected: &[Picked<u32>]) {
    way(&mut self.screen);
    self.screen.settle();
    assert_eq!(take(&self.taken), expected);
    self.screen.leave();
  }
}

fn works(number: u32) -> Helper {
  helper(number, Stands::Works { since: now() })
}

#[test]
fn pane_list_takes_no_press_for_a_row_that_has_just_come_to_its_place() {
  let ways: [(Way, Picked<u32>); 6] = [
    (|screen| screen.click("stop-row-2"), Picked::Stop(2)),
    (|screen| screen.press_without_a_pointer("stop-row-2"), Picked::Stop(2)),
    (|screen| screen.tap_with_finger("stop-row-2"), Picked::Stop(2)),
    (
      |screen| {
        screen.key("Tab");
        while screen.focus().as_deref() != Some("stop-row-2") {
          screen.key("Tab");
        }
        screen.key("Enter");
      },
      Picked::Stop(2),
    ),
    (|screen| screen.click("row-2"), Picked::Chosen(2)),
    (|screen| screen.press_without_a_pointer("row-2"), Picked::Chosen(2)),
  ];
  for (way, picked) in ways {
    let mut moves = Moves::new(works(1));
    moves.first_ends();
    moves.takes(way, &[]);
    moves.screen.wait(TO_SEE_IT - Duration::from_millis(1));
    moves.takes(way, &[]);
    assert_eq!(moves.screen.said("stop-row-2", "a11y_busy"), None);
    moves.screen.wait(Duration::from_millis(1));
    moves.takes(way, &[picked]);
  }
}

#[test]
fn pane_list_takes_no_press_that_began_before_its_row_came() {
  for (is_on, at) in [("stop-row-1", "stop-row-2"), ("row-1", "row-2")] {
    let mut moves = Moves::new(works(1));
    let (x, y) = moves.screen.bounds(is_on).center();
    moves.screen.hold_down(is_on);
    moves.screen.leave();
    moves.first_ends();
    moves.screen.wait(TO_SEE_IT);
    assert_eq!(moves.screen.bounds(at).center().1, y, "{at}");
    moves.screen.let_go_at(x, y);
    moves.screen.settle();
    assert_eq!(take(&moves.taken), [], "{at}");
  }
}

#[test]
fn pane_list_takes_no_press_for_a_button_that_has_just_become_another_one() {
  let mut moves = Moves::new(works(1));
  let stopped = Helper {
    goes_on: GoesOn::AsBefore,
    ..helper(1, Stands::StoppedByYou)
  };
  moves.shows(vec![stopped, works(2), works(3)]);
  let goes_on = |screen: &mut Screen| screen.click("go-on-row-1");
  moves.screen.wait(TO_SEE_IT - Duration::from_millis(1));
  moves.takes(goes_on, &[]);
  moves.takes(|screen| screen.click("row-1"), &[Picked::Chosen(1)]);
  moves.screen.wait(DOUBLE);
  moves.takes(goes_on, &[Picked::GoOn(1)]);
}

#[test]
fn pane_list_takes_no_press_for_a_row_below_one_that_has_grown() {
  let (taken, on_press) = keeps::<Picked<u32>>();
  let refused = Signal::new(Arc::<[(u32, Arc<str>)]>::default());
  let mut screen = {
    let refused = refused.clone();
    Screen::of((WIDE, 300), move |_| {
      let helpers = List {
        on_press: on_press.clone(),
        ..list([works(1), works(2)], None)
      };
      helpers.stops(true, refused.get())
    })
  };
  screen.wait(TO_SEE_IT);
  refused.set([(1, "It has just ended.".into())].into());
  screen.settle();
  screen.click("stop-row-2");
  assert_eq!(take(&taken), []);
  screen.click("stop-row-1");
  assert_eq!(take(&taken), [Picked::Stop(1)], "this one stands where it stood");
}

#[test]
fn pane_list_that_somebody_scrolls_is_pressed_at_once() {
  let (taken, on_press) = keeps::<Picked<u32>>();
  let mut screen = in_a_pane(400, move || List {
    on_press: on_press.clone(),
    is_whole: true,
    ..list((1..=20).map(works).collect::<Vec<_>>(), None)
  });
  screen.wait(TO_SEE_IT);
  screen.scroll("row-2", 200.0);
  screen.settle();
  screen.click("stop-row-8");
  assert_eq!(take(&taken), [Picked::Stop(8)]);
}

#[test]
fn pane_list_takes_no_press_for_a_row_that_a_shrinking_list_brought_back() {
  let (taken, on_press) = keeps::<Picked<u32>>();
  let refused = Signal::new(Arc::<[(u32, Arc<str>)]>::default());
  let mut screen = Screen::of((WIDE, 400), {
    let refused = refused.clone();
    move |_| {
      let helpers = List {
        on_press: on_press.clone(),
        is_whole: true,
        ..list((1..=20).map(works).collect::<Vec<_>>(), None)
      };
      pane(heading(Arc::new(|_| {})))
        .list(helpers.stops(true, refused.get()))
        .below(Row::new().id("below").height(4000.0))
        .into()
    }
  });
  screen.wait(TO_SEE_IT);
  refused.set([(20, "It has just ended. ".repeat(12).into())].into());
  screen.settle();
  screen.scroll("row-2", 10_000.0);
  screen.settle();
  screen.wait(TO_SEE_IT);
  let before = screen.bounds("row-18").y;
  refused.set(Arc::default());
  screen.settle();
  let after = screen.bounds("row-18").y;
  assert!(after > before + 23.0, "{before} to {after}");
  screen.click("stop-row-18");
  assert_eq!(take(&taken), [], "it moved on the screen");
  screen.wait(TO_SEE_IT);
  screen.click("stop-row-18");
  assert_eq!(take(&taken), [Picked::Stop(18)]);
}

#[test]
fn pane_list_forgets_a_press_on_a_control_after_the_row_has_moved() {
  let mut moves = Moves::new(works(1));
  moves.screen.wait(TO_SEE_IT);
  moves.takes(|screen| screen.click("stop-row-1"), &[Picked::Stop(1)]);
  moves.first_ends();
  moves.screen.wait(TO_SEE_IT);
  moves.takes(|screen| screen.press_without_a_pointer("row-1"), &[Picked::Chosen(1)]);
}

#[test]
fn pane_list_keeps_the_row_with_the_focus() {
  let begun = now();
  for over in [Stands::StoppedByYou, Stands::Done { after: None }] {
    let stands = Signal::new(Stands::Works { since: begun });
    let mut screen = {
      let stands = stands.clone();
      in_a_pane(600, move || {
        let stands = stands.get();
        let done = (1..=6).map(|number| helper(number, Stands::Done { after: None }));
        let mut helpers: Vec<_> = done.chain([helper(7, stands)]).collect();
        helpers.sort_by_key(|helper| helper.stands.is_over());
        list(helpers, Some(2))
      })
    };
    while screen.focus().as_deref() != Some("stop-row-7") {
      screen.key("Tab");
    }
    stands.set(over.clone());
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("row-7"), "{over:?}");
    assert_eq!(screen.ids("row-")[0], "row-7");
    while screen.ids("row-")[0] == "row-7" {
      assert!(screen.focus().is_some(), "{over:?}");
      screen.key("Tab");
    }
    assert_eq!(
      screen.ids("row-"),
      ["row-1", "row-2", "row-3", "row-4", "row-5", "row-6"],
      "it is sorted once the focus is somewhere else"
    );
  }
}

#[test]
fn pane_list_says_below_a_row_why_it_was_not_stopped() {
  let why = "The background program is gone, and \u{202e}nothing\u{202c} could be sent to it before it began again";
  let mut screen = Screen::of((280, 400), move |_| {
    let works = || Stands::Works { since: now() };
    let helpers = list([helper(1, works()), helper(2, works())], None);
    let shown = helpers.stops(true, [(1, why.into())].into());
    Column::new().id("list").child(shown).into()
  });
  assert!(says(&screen, "list").contains("The background program is gone"));
  assert!(!screen.texts().contains('\u{202e}'));
  let (first, second) = (screen.bounds("row-1"), screen.bounds("row-2"));
  assert_eq!((first.height, second.height), (36.0, 36.0));
  assert!(
    second.y > first.y + 36.0 + 2.0 * 18.0,
    "it stands between them in several lines"
  );
  let out = screen.sticks_out_of("list");
  assert!(out.is_empty(), "{out:#?}");
  screen.picture("pane-not-stopped");
}

#[test]
fn pane_list_shows_six_and_then_all() {
  let mut screen = in_a_pane(848, || list(files(14), Some("src/file2.rs".into())));
  let rows = |screen: &Screen| screen.ids("row-").len();
  assert_eq!(rows(&screen), 6);
  assert_eq!(says(&screen, "more-row"), "Show more · 8");
  screen.click("more-row");
  assert_eq!(rows(&screen), 14);
  assert_eq!(says(&screen, "more-row"), "Show less");
  screen.click("more-row");
  assert_eq!(rows(&screen), 6);
  let few = in_a_pane(848, || list(files(6), None));
  assert_eq!(rows(&few), 6);
  assert!(!few.is_there("more-row"));
  let whole = in_a_pane(848, || List {
    is_whole: true,
    ..list(files(14), None)
  });
  assert_eq!(rows(&whole), 14);
  assert!(!whole.is_there("more-row"));
}

#[test]
fn pane_list_hears_a_press_on_the_whole_of_each_row_beside_its_bar() {
  let (taken, on_press) = keeps::<Picked<u32>>();
  let helpers: Vec<_> = (1..=40)
    .map(|number| helper(number, Stands::Works { since: now() }))
    .collect();
  let mut screen = in_a_pane(600, move || List {
    on_press: on_press.clone(),
    is_whole: true,
    ..list(helpers.clone(), None)
  });
  let bar = screen.bar_beside("row-1");
  for from_edge in [0.5, 2.0, 4.0, 6.0] {
    for (id, expected) in [("row-1", Picked::Chosen(1)), ("stop-row-1", Picked::Stop(1))] {
      let place = screen.bounds(id);
      screen.click_at(
        place.x + place.width - from_edge,
        place.center().1,
        MouseButton::Left,
        1,
      );
      screen.wait(DOUBLE);
      assert_eq!(take(&taken), [expected], "{from_edge} from the edge of {id}");
    }
  }
  screen.picture("pane-list-bar");
  screen.drag((bar.x + 2.0, bar.y + 10.0), (bar.x + 2.0, 600.0));
  screen.settle();
  assert!(screen.in_view("row-40") && !screen.in_view("row-1"));
}

#[test]
fn pane_list_is_open_where_the_chosen_one_would_be_hidden() {
  let chosen = Signal::new(Arc::<str>::from("src/file31.rs"));
  let mut screen = {
    let chosen = chosen.clone();
    let (items, on_press) = (files(40), {
      let chosen = chosen.clone();
      Arc::new(move |picked| {
        if let Picked::Chosen(path) = picked {
          chosen.set(path);
        }
      })
    });
    in_a_pane(600, move || List {
      on_press: on_press.clone(),
      ..list(items.clone(), Some(chosen.get()))
    })
  };
  let rows = |screen: &Screen| screen.ids("row-").len();
  let chooses = |screen: &mut Screen, path: &str| {
    chosen.set(path.into());
    screen.settle();
  };
  assert_eq!(rows(&screen), 40);
  assert!(screen.in_view("row-src/file31.rs"));
  assert!(screen.in_view("row-src/file30.rs"), "one sees that there is more above");
  assert!(!screen.in_view("row-src/file1.rs"));

  let before = screen.bounds("row-src/file33.rs").y;
  screen.click("row-src/file33.rs");
  assert_eq!(
    screen.bounds("row-src/file33.rs").y,
    before,
    "what is seen stays where it is"
  );

  chooses(&mut screen, "src/file2.rs");
  assert_eq!(rows(&screen), 40, "it was used, so it stays open");
  assert!(screen.in_view("row-src/file2.rs"));

  chooses(&mut screen, "src/file40.rs");
  assert!(screen.in_view("row-src/file40.rs"));
  screen.key("End");
  screen.click("row-src/file40.rs");
  screen.key("Tab");
  screen.key("Enter");
  assert_eq!(rows(&screen), 6, "“Show less” counts, whatever is chosen");
  assert_eq!(*chosen.get_untracked(), *"src/file40.rs");
  chooses(&mut screen, "src/file39.rs");
  assert_eq!(rows(&screen), 40);
  assert!(screen.in_view("row-src/file39.rs"));

  screen.click("more-row");
  assert_eq!(rows(&screen), 6);
  chooses(&mut screen, "src/file2.rs");
  assert_eq!(rows(&screen), 6);
  chooses(&mut screen, "src/file39.rs");
  assert_eq!(rows(&screen), 40, "it is chosen anew");
  assert!(screen.in_view("row-src/file39.rs"));
}

#[test]
fn pane_list_comes_to_what_is_chosen_again() {
  let chosen = Signal::new(Some(Arc::<str>::from("src/file31.rs")));
  let mut screen = {
    let (chosen, items) = (chosen.clone(), files(40));
    in_a_pane(600, move || list(items.clone(), chosen.get()))
  };
  screen.scroll("row-src/file31.rs", -10_000.0);
  screen.settle();
  assert!(!screen.in_view("row-src/file31.rs"));
  chosen.set(None);
  screen.settle();
  chosen.set(Some("src/file31.rs".into()));
  screen.settle();
  assert!(screen.in_view("row-src/file31.rs"));
}

#[test]
fn pane_list_leaves_room_for_what_is_below() {
  let mut screen = in_a_pane(444, || list(files(100), Some("src/file50.rs".into())));
  let below = screen.bounds("below").y;
  assert_eq!(below, 44.0 + 220.0, "a little more than half");
  assert!(screen.in_view("row-src/file50.rs"));
  screen.scroll("row-src/file50.rs", 10_000.0);
  screen.settle();
  assert!(screen.in_view("more-row"));
  assert_eq!(screen.bounds("below").y, below);

  let mut alone = Screen::of((WIDE, 444), |_| {
    pane(heading(Arc::new(|_| {}))).list(list(files(100), None)).into()
  });
  alone.click("more-row");
  alone.key("Shift+Tab");
  assert_eq!(alone.focus().as_deref(), Some("row-src/file100.rs"));
  assert!(alone.in_view("row-src/file100.rs"));
}

#[test]
fn pane_gives_what_is_below_all_the_rest() {
  let text = |id: &str| code::File {
    id: id.into(),
    label: "csv.rs".into(),
    text: "let row = 1;\n".repeat(200).into(),
    missing: 0,
    stands: code::Stands::InPane,
  };
  let mut screen = Screen::of((WIDE, 600), move |_| {
    let shows = Column::new().size(520.0, 600.0);
    let pane = pane(heading(Arc::new(|_| {}))).below(text("text"));
    shows.child(pane).into()
  });
  let file = screen.bounds("text");
  assert_eq!((file.y, file.width, file.height), (44.0, 520.0, 556.0));
}

#[test]
fn pane_list_says_what_was_done_to_a_file() {
  let by = |by: Option<&str>, how, from: Option<&str>, path: &str| File {
    path: path.into(),
    from: from.map(Arc::from),
    how,
    lines: None,
    applied_by: by.map(Arc::from),
    instead_of_folder: None,
  };
  let codex = Some("Codex");
  let rows = [
    (
      by(codex, How::Changed, None, "src/import/a.rs"),
      "a.rs · src/import, by Codex",
    ),
    (by(codex, How::New, None, "b.md"), "b.md · by Codex"),
    (
      by(codex, How::Deleted, None, "src/c.rs"),
      "c.rs · src, deleted by Codex",
    ),
    (by(None, How::Changed, None, "src/d.rs"), "d.rs · src, not applied yet"),
    (
      by(None, How::Deleted, None, "src/e.rs"),
      "e.rs · src, deleted, not applied yet",
    ),
    (
      by(codex, How::Changed, Some("src/old/f.rs"), "src/f.rs"),
      "f.rs · src, was in src/old, by Codex",
    ),
    (
      by(codex, How::Changed, Some("src/h.rs"), "src/g.rs"),
      "g.rs · src, was h.rs, by Codex",
    ),
    (
      by(
        codex,
        How::Changed,
        None,
        "src/import/operators/scandinavia/north_harbours.rs",
      ),
      "north_harbours.rs · src/…/scandinavia, by Codex",
    ),
    (
      by(
        codex,
        How::Changed,
        Some("src/import/formats/before-2026/i.rs"),
        "src/i.rs",
      ),
      "i.rs · src, was in …ats/before-2026, by Codex",
    ),
    (
      File {
        instead_of_folder: Some("src/import".into()),
        ..by(
          Some("winter · Codex"),
          How::Changed,
          None,
          r"E:\app\.simpleharness\worktrees\winter\src\import\w.rs",
        )
      },
      "w.rs · src/import, by winter · Codex",
    ),
  ];
  let items: Vec<_> = rows.iter().map(|(file, _)| file.clone()).collect();
  let mut screen = in_a_pane(1000, move || List {
    is_whole: true,
    ..list(items.clone(), None)
  });
  for (file, expected) in &rows {
    assert_eq!(says(&screen, &format!("row-{}", file.path)), *expected);
  }
  let (deep, was_deep) = (
    "src/import/operators/scandinavia/north_harbours.rs",
    "src/i.rs\nwas in src/import/formats/before-2026",
  );
  stays_under_the_pointer(&mut screen, &format!("row-{deep}"), deep);
  stays_under_the_pointer(&mut screen, "row-src/i.rs", was_deep);
  screen.hover("row-src/i.rs");
  screen.wait(REST);
  screen.picture("pane-whole-path");
  while screen.focus() != Some(format!("row-{deep}")) {
    screen.key("Tab");
  }
  screen.wait(REST);
  assert!(screen.shows(deep));
}

#[test]
fn pane_says_of_a_file_that_a_refused_change_was_not_applied() {
  let file = |path: &str, how| {
    NotApplied(File {
      path: path.into(),
      from: None,
      how,
      lines: None,
      applied_by: None,
      instead_of_folder: None,
    })
  };
  let items = vec![file("src/a.rs", How::Changed), file("src/b.rs", How::Deleted)];
  let screen = in_a_pane(1000, move || list(items.clone(), None));
  assert_eq!(says(&screen, "row-src/a.rs"), "a.rs · src, not applied");
  assert_eq!(says(&screen, "row-src/b.rs"), "b.rs · src, not applied");
}

/// The texts of a row have tips of their own, which come later than what is around them.
#[track_caller]
fn stays_under_the_pointer(screen: &mut Screen, row: &str, whole: &str) {
  assert!(!screen.shows(whole), "{row}");
  let bounds = screen.bounds(row);
  for right in [12.0, 40.0, bounds.width / 2.0, bounds.width - 12.0] {
    screen.hover_at(bounds.x + right, bounds.center().1);
    screen.wait(REST);
    screen.wait(REST);
    assert!(screen.shows(whole), "{right} from the left of {row}");
  }
  screen.leave();
  screen.wait(REST);
  // It fades out, and nothing but what the pointer comes to asks for a frame here.
  screen.hover("close-changes");
  assert!(!screen.shows(whole), "{row}");
}

#[test]
fn pane_list_lays_no_tip_over_the_row_that_is_pressed_next() {
  const PLACE: f32 = 600.0;
  let deep = |number: usize| format!("src/{}file{number}.rs", "timetables/of/the/harbour/".repeat(4));
  let long = |number: usize| format!("src/{}{number}.rs", "timetables_of_the_harbour_office_".repeat(3));
  for path in [&deep as &dyn Fn(usize) -> String, &long] {
    let (taken, on_press) = keeps();
    let files: Arc<[File]> = (0..4).map(|number| file(&path(number))).collect();
    let mut screen = Screen::of((PLACE as u32 + WIDE, 600), move |_| {
      let list = List {
        on_press: on_press.clone(),
        ..list(files.clone(), None)
      };
      let pane = pane(heading(Arc::new(|_| {}))).list(list);
      let pane = Column::new().size(WIDE as f32, 600.0).child(pane);
      Row::new()
        .child(Row::new().width(PLACE).flex_shrink(0.0))
        .child(pane)
        .into()
    });
    for (from, to) in (1..4).flat_map(|at| [(at - 1, at), (at, at - 1)]) {
      screen.leave();
      screen.wait(REST);
      let row = screen.bounds(&format!("row-{}", path(from)));
      screen.hover_at(row.x + 60.0, row.center().1);
      screen.wait(REST);
      let tip = screen.painted().last().map(|tip| tip.x + tip.width).unwrap();
      assert!(tip <= PLACE, "{tip} for {}", path(from));
      if (from, to) == (1, 2) {
        screen.picture(&format!(
          "pane-tip-{}",
          if path(0) == deep(0) { "whole" } else { "cut" }
        ));
      }
      screen.click(&format!("row-{}", path(to)));
      let taken = take(&taken);
      let [Picked::Chosen(chosen)] = &taken[..] else {
        panic!("{}", taken.len())
      };
      assert_eq!(**chosen, *path(to));
    }
  }
}

#[test]
fn pane_list_lays_no_tip_over_the_row_that_is_pressed_next_in_a_pane_that_fills_the_window() {
  const HIGH: u32 = 800;
  let long = " --test csv_rows".repeat(60);
  let task = |id, long: &str| Task {
    id,
    command: format!("cargo test{long} \\\n  --test number_{id}").into(),
    agent: "Codex".into(),
    says: None,
    state: State::Done { after: Some(1000) },
    has_left_programs: false,
    is_stopping: false,
  };
  let tasks = Arc::new([task(1, ""), task(2, &long), task(3, ""), task(4, &long)]);
  // Over a list with little below it the card stands above the first row.
  for (named, from_top) in [("below", 0.0), ("above", 560.0)] {
    let (taken, on_press) = keeps();
    let tasks = tasks.clone();
    let mut screen = Screen::of((900, HIGH), move |_| {
      let list = List {
        on_press: on_press.clone(),
        ..list(tasks.to_vec(), None)
      };
      let pane = pane(heading(Arc::new(|_| {}))).list(list);
      let pane = Column::new().size(900.0, HIGH as f32 - from_top).child(pane);
      Column::new()
        .child(Row::new().height(from_top).flex_shrink(0.0))
        .child(pane)
        .into()
    });
    let (first, last) = (screen.bounds("row-1"), screen.bounds("row-4"));
    for (from, to) in (2..=4).flat_map(|at| [(at - 1, at), (at, at - 1)]) {
      screen.leave();
      screen.wait(REST);
      screen.hover("close-changes");
      screen.wait(REST);
      screen.hover(&format!("row-{from}"));
      screen.wait(REST);
      assert!(screen.shows(&format!("\n  --test number_{from}")), "{named} {from}");
      let card = screen
        .painted()
        .last()
        .map(|card| (card.y, card.y + card.height))
        .unwrap();
      let is_clear = card.0 >= last.y + last.height || card.1 <= first.y;
      assert!(is_clear, "{named} {from}: {card:?}");
      if from == 2 {
        screen.picture(&format!("pane-whole-{named}"));
      }
      screen.click(&format!("row-{to}"));
      let taken = take(&taken);
      let [Picked::Chosen(chosen)] = &taken[..] else {
        panic!("{named} {from} {to}: {}", taken.len())
      };
      assert_eq!(*chosen, to);
    }
  }
}

#[test]
fn pane_list_lets_the_mouse_scroll_a_long_command_that_stands_right_below_its_row() {
  let task = Task {
    id: 1,
    command: "cargo test --test csv_rows\n".repeat(250).into(),
    agent: "Codex".into(),
    says: None,
    state: State::Done { after: Some(1000) },
    has_left_programs: false,
    is_stopping: false,
  };
  let mut screen = in_a_pane(800, move || list([task.clone()], None));
  screen.hover("row-1");
  screen.wait(REST);
  screen.hover("whole-row-1");
  screen.wait(REST);
  let top = screen.bounds("whole-row-1-says").y;
  screen.scroll("whole-row-1", 200.0);
  screen.wait(REST);
  assert!(screen.bounds("whole-row-1-says").y < top);
}

#[test]
fn pane_list_shows_all_of_a_long_command() {
  let begins = format!("cargo test --workspace{}", " --test csv_rows".repeat(240));
  assert!(begins.len() > 3800);
  let task = |id, ends: &str| Task {
    id,
    command: format!("{begins}{ends}").into(),
    agent: "Codex".into(),
    says: None,
    state: State::Running { since: now() - 60_000 },
    has_left_programs: false,
    is_stopping: false,
  };
  let tasks = [task(1, " \\\n  --test arrivals"), task(2, " \\\n  --test departures")];
  let mut screen = in_a_pane(800, move || list(tasks.clone(), None));
  let first = &begins[..600];
  for (row, ends) in [("row-1", "\\\n  --test arrivals"), ("row-2", "\\\n  --test departures")] {
    assert_eq!(says(&screen, row), format!("{first}… · Codex 1 min Stop"));
    stays_under_the_pointer(&mut screen, row, ends);
  }
  let shown = |screen: &mut Screen| screen.texts().matches(first).count();
  assert_eq!(shown(&mut screen), 2);
  screen.hover("row-1");
  screen.wait(REST);
  screen.wait(REST);
  assert_eq!(shown(&mut screen), 3, "the name has a tip of its own beside the whole");
}

#[test]
fn pane_list_says_what_the_agent_says_of_a_command_over_all_of_it() {
  let long = format!("cargo test{}", " --test csv_rows".repeat(100));
  let task = |id, command: &str| Task {
    id,
    command: command.into(),
    agent: "DeepSeek, for Codex".into(),
    says: Some("Runs the\n tests".into()),
    state: State::Done { after: Some(1000) },
    has_left_programs: false,
    is_stopping: false,
  };
  let tasks = [task(1, "npm test"), task(2, &long)];
  let mut screen = in_a_pane(800, move || list(tasks.clone(), None));
  let said = "DeepSeek, for Codex: Runs the tests";
  assert_eq!(says(&screen, "row-1"), "Runs the tests · DeepSeek, for Codex 1 s");
  for row in ["row-1", "row-2"] {
    stays_under_the_pointer(&mut screen, row, said);
  }
  screen.hover("row-1");
  screen.wait(REST);
  screen.wait(REST);
  assert_eq!(
    screen.texts().matches("npm test").count(),
    1,
    "never without the command"
  );
  screen.picture("pane-explained");
  screen.leave();
  screen.hover("close-changes");
  screen.wait(REST);
  while screen.focus().as_deref() != Some("row-1") {
    screen.key("Tab");
  }
  screen.wait(REST);
  assert!(screen.shows(said));
}

#[test]
fn pane_list_shows_a_command_of_several_lines_as_it_is() {
  let command = "cd src\n# Only the import\ncargo test";
  let task = Task {
    id: 1,
    command: command.into(),
    agent: "Codex".into(),
    says: None,
    state: State::Done { after: Some(1000) },
    has_left_programs: false,
    is_stopping: false,
  };
  let mut screen = in_a_pane(800, move || list([task.clone()], None));
  stays_under_the_pointer(&mut screen, "row-1", command);
}

#[test]
fn pane_list_shows_the_end_of_a_long_command_by_the_keyboard() {
  let task = Task {
    id: 1,
    command: "cargo test --test csv_rows\n".repeat(250).into(),
    agent: "Codex".into(),
    says: None,
    state: State::Done { after: Some(1000) },
    has_left_programs: false,
    is_stopping: false,
  };
  let mut screen = in_a_pane(800, move || list([task.clone()], None));
  while screen.focus().as_deref() != Some("row-1") {
    screen.key("Tab");
  }
  screen.wait(REST);
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("whole-row-1"));
  let (room, text) = (screen.bounds("whole-row-1"), screen.bounds("whole-row-1-says"));
  assert!(text.height > 4.0 * room.height);
  assert_eq!(text.y, room.y);
  screen.key("End");
  screen.wait(REST);
  let text = screen.bounds("whole-row-1-says");
  assert!((text.y + text.height - room.y - room.height).abs() < 0.5);
  screen.key("Tab");
  screen.wait(REST);
  assert!(!screen.is_there("whole-row-1"));
}

#[test]
fn pane_list_scrolls_a_long_command_that_still_runs_with_the_arrow_keys() {
  let task = Task {
    id: 1,
    command: "cargo test --test csv_rows\n".repeat(250).into(),
    agent: "Codex".into(),
    says: None,
    state: State::Running { since: now() - 60_000 },
    has_left_programs: false,
    is_stopping: false,
  };
  let mut screen = in_a_pane(800, move || list([task.clone()], None));
  while screen.focus().as_deref() != Some("row-1") {
    screen.key("Tab");
  }
  screen.wait(REST);
  for stop in ["stop-row-1", "whole-row-1"] {
    screen.key("Tab");
    screen.wait(REST);
    assert_eq!(screen.focus().as_deref(), Some(stop));
  }
  let top = screen.bounds("whole-row-1-says").y;
  for _ in 0..3 {
    screen.key("Down");
  }
  screen.wait(REST);
  let below = screen.bounds("whole-row-1-says").y;
  assert!(below < top - 30.0, "{top} {below}");
  screen.key("Up");
  screen.wait(REST);
  let above = screen.bounds("whole-row-1-says").y;
  assert!(below < above && above < top, "{top} {above} {below}");
}

#[test]
fn pane_list_keeps_its_measures_with_names_of_any_length() {
  let command = format!("cargo test{}", " --test csv_rows\n".repeat(250));
  assert!(command.len() > 4000);
  let deep = "timetables/checked-by-hand/".repeat(9);
  let paths = [
    format!("{deep}ferries.csv"),
    format!("src/{}.rs", "departures_".repeat(22)),
    "תחבורה/לוחות-זמנים/מעבורות.csv".to_owned(),
    "notes/\u{202e}fdp.exe".to_owned(),
  ];
  assert!(paths[0].len() > 250 && paths[1].len() > 240);
  for wide in [WIDE, 280] {
    let items: Vec<_> = paths.iter().map(|path| file(path)).collect();
    let task = Task {
      id: 7,
      command: command.as_str().into(),
      agent: "Codex ".repeat(20).into(),
      says: None,
      state: State::Running { since: now() - 75_000 },
      has_left_programs: false,
      is_stopping: false,
    };
    let mut screen = Screen::of((wide, 700), move |_| {
      let tasks = List {
        id: "task".into(),
        ..list([task.clone()], None)
      };
      Column::new()
        .id("lists")
        .child(Column::new().child(list(items.clone(), None)))
        .child(Column::new().child(tasks))
        .into()
    });
    let out = screen.sticks_out_of("lists");
    assert!(out.is_empty(), "{out:#?}");
    for id in paths
      .iter()
      .map(|path| format!("row-{path}"))
      .chain(["task-7".to_owned()])
    {
      let bounds = screen.bounds(&id);
      assert_eq!((bounds.width, bounds.height), (wide as f32 - 16.0, 36.0), "{id}");
    }
    let (row, stop) = (screen.bounds("task-7"), screen.bounds("stop-task-7"));
    assert_eq!(stop.x + stop.width, row.x + row.width - 8.0);
    assert!(says(&screen, "task-7").ends_with("1 min Stop"));
    assert!(!screen.texts().contains('\u{202e}'));
    let hebrew = says(&screen, "row-תחבורה/לוחות-זמנים/מעבורות.csv");
    assert!(
      hebrew.contains(" · \u{200e}תחבורה/לוחות-זמנים, by Claude Code"),
      "{hebrew}"
    );
    screen.picture(&format!("pane-long-names-{wide}"));
    screen.hover("task-7");
    screen.wait(REST);
    screen.picture(&format!("pane-long-names-{wide}-whole"));
  }
}

#[test]
fn pane_list_renders_only_what_changed() {
  let chosen = Signal::new(1);
  let begun = now();
  let mut screen = {
    let chosen = chosen.clone();
    let runs = |number| helper(number, Stands::Works { since: begun });
    let done = |number| helper(number, Stands::Done { after: Some(1000) });
    let items: Arc<[Helper]> = [runs(1)].into_iter().chain((2..=100).map(done)).collect();
    let on_press: Arc<dyn Fn(Picked<u32>) + Send + Sync> = Arc::new(|_| {});
    let heading = heading(Arc::new(|_| {}));
    Screen::of((WIDE, 600), move |_| {
      let list = List {
        on_press: on_press.clone(),
        ..list(items.clone(), Some(chosen.get()))
      };
      pane(heading.clone()).list(list).into()
    })
  };
  screen.click("more-row");
  screen.leave();
  screen.wait(REST);
  let renders = screen.renders(|screen| screen.wait(Duration::from_secs(1)));
  assert_eq!(renders.values().sum::<usize>(), 1, "one row counts: {renders:?}");
  let renders = screen.renders(|screen| {
    screen.hover("row-2");
    screen.leave();
  });
  assert!(!renders.keys().any(|name| name.starts_with("ListView")), "{renders:?}");
  let renders = screen.renders(|_| chosen.set(3));
  let rows: usize = renders
    .iter()
    .filter(|(name, _)| name.starts_with("Line"))
    .map(|(_, times)| times)
    .sum();
  assert_eq!(rows, 2, "the one before and the new one: {renders:?}");
  assert!(!renders.contains_key("HeadingView"), "{renders:?}");
}

#[test]
fn pane_list_follows_a_command_by_the_minute() {
  let since = now() - 3 * 60_000;
  let mut screen = in_a_pane(600, move || {
    let task = Task {
      id: 1,
      command: "cargo run -- serve".into(),
      agent: "Codex".into(),
      says: None,
      state: State::Running { since },
      has_left_programs: false,
      is_stopping: false,
    };
    list([task], None)
  });
  assert_eq!(says(&screen, "row-1"), "cargo run -- serve · Codex 3 min Stop");
  let renders = screen.renders(|screen| screen.wait(Duration::from_secs(50)));
  rendered(&renders, &[]);
  screen.wait(Duration::from_secs(10));
  assert_eq!(says(&screen, "row-1"), "cargo run -- serve · Codex 4 min Stop");
}

#[test]
fn pane_looks_the_same_if_a_component_brings_its_list() {
  fn looks(draws: impl Fn(List<File>, Row) -> Pane + Send + Sync + 'static, ids: &[&str]) -> Vec<(f32, f32, f32, f32)> {
    let items = files(14);
    let mut screen = Screen::of((WIDE, 600), move |_| {
      let below = Row::new().id("below").height(4000.0);
      draws(list(items.clone(), Some("src/file1.rs".into())), below).into()
    });
    screen.click("more-row");
    screen.settle();
    let mut painted: Vec<_> = screen
      .painted()
      .iter()
      .map(|quad| (quad.x, quad.y, quad.width, quad.height))
      .collect();
    painted.extend(ids.iter().map(|id| {
      let bounds = screen.bounds(id);
      (bounds.x, bounds.y, bounds.width, bounds.height)
    }));
    painted
  }
  let top = || pane(heading(Arc::new(|_| {})));
  let ids = ["close-changes", "row-src/file1.rs", "more-row", "below"];
  assert_eq!(
    looks(move |list, below| top().holds(halves(list, Some(below.into()))), &ids),
    looks(move |list, below| top().list(list).below(below), &ids)
  );
  assert_eq!(
    looks(move |list, _| top().holds(halves(list, None)), &ids[..3]),
    looks(move |list, _| top().list(list), &ids[..3])
  );
}

#[test]
fn pane_says_what_is_there_in_place_of_a_file() {
  let name = "departures_and_arrivals_".repeat(10);
  let mut screen = Screen::of((300, 400), move |_| {
    let says = nothing(&format!("{name}.sqlite is as it was again"));
    pane(heading(Arc::new(|_| {})))
      .below(Column::new().id("says").child(says))
      .into()
  });
  assert!(screen.shows("as it was again"));
  let out = screen.sticks_out_of("says");
  assert!(out.is_empty(), "{out:#?}");
}
