use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row};
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::approval::Mode;
use simpleharness_ui::controls::{icon_button, input, main, plain, symbol};
use simpleharness_ui::menu::{Handle, item, menu};
use simpleharness_ui::theme::{self, icon};
use simpleharness_ui::words;

use crate::support::Screen;

const PLUS: &str = "\u{e13d}";
const UNKNOWN: &str = "ferry";
/// lurq has a drawing of its own for it, in another hand than Lucide's.
const OF_LURQ: &str = "home";

type Draws = fn(&mut Ctx, &'static str) -> Element;

const PLACES: [(&str, Draws); 6] = [
  ("alone", |_, name| symbol(name).id("alone").into()),
  ("before the words of a button", |_, name| {
    main("Add server").icon(name).into()
  }),
  ("after the words of a button", |_, name| {
    main("Add server").trailing_icon(name).into()
  }),
  ("a button without words", |_, name| icon_button(name, "Close").into()),
  ("in a field", |_, name| {
    input("Search", &Signal::new(String::new())).icon(name).into()
  }),
  ("in a menu", |ctx, name| {
    let handle = Handle::new(ctx);
    let button = handle.on(plain("Menu").id("opens"));
    let menu = menu(&handle).item(item("Add project").icon(name));
    Row::new().child(button).child(menu).into()
  }),
];

fn shown(draws: Draws, name: &'static str) -> Screen {
  let mut screen = Screen::of((400, 300), move |ctx| draws(ctx, name));
  if screen.is_there("opens") {
    screen.click("opens");
  }
  screen.settle();
  screen
}

#[test]
fn symbols_that_are_unknown_end_a_test_wherever_they_are_drawn() {
  for (place, draws) in PLACES {
    shown(draws, "plus");
    for name in [UNKNOWN, OF_LURQ] {
      let ended = catch_unwind(AssertUnwindSafe(|| drop(shown(draws, name))));
      let Err(why) = ended else {
        panic!("`{name}` {place} is drawn without a word");
      };
      let why = why.downcast::<String>().unwrap();
      assert_eq!(*why, format!("the theme has no symbol `{name}`"), "{place}");
    }
  }
}

#[test]
fn symbols_that_are_unknown_leave_their_place_empty_for_a_person() {
  theme::leave_unknown_symbols_empty();
  for (place, draws) in PLACES {
    let [known, unknown] = ["plus", UNKNOWN].map(|name| shown(draws, name).texts());
    assert!(known.contains(PLUS), "{place}: {known}");
    let others = known.split_whitespace().filter(|text| *text != PLUS);
    assert!(unknown.split_whitespace().eq(others), "{place}: {unknown}");
  }
  let mut alone = shown(PLACES[0].1, UNKNOWN);
  let bounds = alone.bounds("alone");
  assert_eq!((bounds.width, bounds.height), (16.0, 16.0));
  let presses = Arc::new(AtomicUsize::new(0));
  let pressed = presses.clone();
  let mut screen = Screen::of((400, 300), move |_| {
    let pressed = pressed.clone();
    let button = main("Add server").icon(UNKNOWN).id("add").on_click(move |_| {
      pressed.fetch_add(1, Ordering::Relaxed);
    });
    Column::new().child(button).into()
  });
  screen.click("add");
  assert_eq!(presses.load(Ordering::Relaxed), 1);
}

#[test]
fn symbols_that_come_as_data_are_all_known() {
  let agents = ["Claude Code", "Codex", "DeepSeek", "OpenRouter", ""].map(words::agent_symbol);
  let modes = [Mode::Read, Mode::Write, Mode::Autopilot].map(words::mode_symbol);
  let files = ["logo.svg", "README.md", "harbours.csv", "csv.rs", "Makefile", ""].map(words::file_symbol);
  for name in agents.into_iter().chain(modes).chain(files).chain(theme::symbols()) {
    let _ = icon(name);
  }
}
