use std::time::Duration;

use lurq::app::events::MouseButton;
use simpleharness::place::{Page, Pane, Place};
use simpleharness_ui::motion::{GOES, OPENS, TAKES_A_PLACE};
use simpleharness_ui::sidebar;
use url::Url;

use super::{CHANGES, at, loses_the_runner};
use crate::support::scene::{self, CSV, PARSER};
use crate::support::screen::{SIZE, Screen};
use crate::support::stage::Stage;

const SIDEBAR: &str = "title-bar-sidebar";
const DETAILS: &str = "title-bar-details";
const FRAME: Duration = Duration::from_millis(16);
const LONG_ENOUGH: Duration = Duration::from_millis(48);

fn held(stage: &Stage, width: u32) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.resize(width, SIZE.1);
  screen.open(CSV);
  screen.settle();
  screen.hold_still();
  screen
}

fn presses(screen: &mut Screen<'_>, id: &str) {
  screen.click(id);
  screen.after(Duration::ZERO);
}

fn page(screen: &mut Screen<'_>) -> (f32, f32) {
  at(screen, "page").unwrap()
}

fn middle_of_box(screen: &mut Screen<'_>) -> f32 {
  let bounds = screen.bounds("message-text");
  bounds.x + bounds.width / 2.0
}

fn is_between(now: f32, one: f32, other: f32) -> bool {
  now > one.min(other) + 1.0 && now < one.max(other) - 1.0
}

/// Of all that is not wholly seen, such as what is dimmed.
fn faded(screen: &Screen<'_>) -> Vec<f32> {
  let list = screen.drawn();
  let mut faded: Vec<f32> = list.layers.iter().map(|layer| layer.opacity).collect();
  faded.retain(|seen| *seen > 0.0 && *seen < 1.0);
  faded.sort_by(f32::total_cmp);
  faded.dedup();
  faded
}

/// Also those of what is on its way out, which has no name any more.
fn letters_between(screen: &Screen<'_>, (from, to): (f32, f32)) -> usize {
  let list = screen.drawn();
  let letters = list.glyphs.iter();
  let letters = letters.filter(|glyph| glyph.y > 60.0 && (from..to).contains(&glyph.x));
  letters.count()
}

#[test]
fn sliding_takes_the_sidebar_out_to_the_left_and_in_again() {
  let stage = Stage::drawn();
  let mut screen = held(&stage, SIZE.0);
  let (open, title) = (page(&mut screen), screen.bounds("title-bar-name").x);
  let of_box = (middle_of_box(&mut screen), screen.bounds("message-text").width);
  presses(&mut screen, SIDEBAR);
  assert_eq!(page(&mut screen), open, "it only begins");
  assert!(!screen.is_there("place-of-sidebar"), "nobody presses what goes");
  screen.after(LONG_ENOUGH);
  let (left, right) = page(&mut screen);
  assert!(is_between(left, 8.0, sidebar::WIDTH), "{left}");
  assert_eq!(right, open.1);
  assert!(letters_between(&screen, (0.0, left)) > 10, "it is still seen");
  screen.picture_of_a_moment("sliding-sidebar");
  let half = middle_of_box(&mut screen);
  assert!(is_between(half, of_box.0, of_box.0 - 130.0), "{half}");
  assert!(screen.bounds("title-bar-name").x < title);
  screen.after(TAKES_A_PLACE);
  screen.after(Duration::ZERO);
  assert_eq!(page(&mut screen), (8.0, open.1));
  assert_eq!(middle_of_box(&mut screen), of_box.0 - 130.0);
  let without = screen.bounds("title-bar-name").x;
  assert_eq!(letters_between(&screen, (0.0, 8.0)), 0);

  presses(&mut screen, SIDEBAR);
  assert_eq!(page(&mut screen).0, 8.0);
  screen.after(LONG_ENOUGH);
  let (left, place) = (page(&mut screen).0, screen.bounds("place-of-sidebar"));
  assert!(is_between(left, 8.0, sidebar::WIDTH), "{left}");
  assert_eq!((place.x + place.width, place.width), (left, sidebar::WIDTH));
  assert!(is_between(screen.bounds("title-bar-name").x, without, title));
  screen.after(TAKES_A_PLACE);
  screen.after(Duration::ZERO);
  assert_eq!(page(&mut screen), open);
  assert_eq!(screen.bounds("title-bar-name").x, title);
  assert_eq!(
    (middle_of_box(&mut screen), screen.bounds("message-text").width),
    of_box
  );
}

#[test]
fn sliding_brings_a_pane_from_the_right_over_the_cards() {
  let stage = Stage::drawn();
  let mut screen = held(&stage, SIZE.0);
  let cards = screen.bounds("place-of-details");
  presses(&mut screen, "title-bar-changes");
  let begins = screen.bounds("place-of-panes");
  assert_eq!((begins.x, begins.width), (SIZE.0 as f32, 520.0));
  let mut before = page(&mut screen).1;
  for _ in 0..4 {
    screen.after(FRAME);
    let (pane, ends) = (screen.bounds("place-of-panes"), page(&mut screen).1);
    assert_eq!((pane.width, pane.x), (520.0, ends + 8.0));
    assert!(ends <= before, "{ends} after {before}");
    before = ends;
  }
  assert!(is_between(before, 1000.0, 1528.0), "{before}");
  if before > cards.x + 20.0 {
    assert!(letters_between(&screen, (cards.x, before)) > 0, "the cards stay there");
  }
  screen.picture_of_a_moment("sliding-pane");
  screen.after(TAKES_A_PLACE);
  screen.after(Duration::ZERO);
  assert_eq!(at(&mut screen, "place-of-panes"), Some((1008.0, 1528.0)));

  presses(&mut screen, "title-bar-changes");
  assert!(!screen.is_there("place-of-panes"));
  assert_eq!(page(&mut screen).1, 1000.0);
  screen.after(LONG_ENOUGH);
  let ends = page(&mut screen).1;
  assert!(is_between(ends, 1000.0, 1528.0), "{ends}");
  let seen = letters_between(&screen, (ends + 8.0, SIZE.0 as f32));
  assert!(seen > 10, "it is still seen: {seen}");
  let coming = screen.bounds("place-of-details");
  assert!(
    (coming.x - cards.x).abs() < 1.0 || coming.x + 300.0 > ends,
    "{coming:?}"
  );
  screen.after(TAKES_A_PLACE);
  screen.after(Duration::ZERO);
  assert_eq!(page(&mut screen).1, 1528.0);
  assert_eq!(screen.bounds("place-of-details"), cards);
}

#[test]
fn sliding_turns_round_from_where_it_is() {
  let stage = Stage::drawn();
  let mut screen = held(&stage, SIZE.0);
  for (button, at_rest) in [(SIDEBAR, page(&mut screen)), ("title-bar-changes", page(&mut screen))] {
    presses(&mut screen, button);
    screen.after(LONG_ENOUGH);
    let before = page(&mut screen);
    assert_ne!(before, at_rest, "{button}");
    screen.click(button);
    let after = page(&mut screen);
    let turned = (after.0 - before.0).abs() + (after.1 - before.1).abs();
    assert!(turned < 1.0, "{button}: {before:?}, then {after:?}");
    screen.after(TAKES_A_PLACE + FRAME);
    screen.after(Duration::ZERO);
    assert_eq!(page(&mut screen), at_rest, "{button}");
  }
}

#[test]
fn sliding_moves_both_sides_at_once() {
  let stage = Stage::drawn();
  let mut screen = held(&stage, SIZE.0);
  presses(&mut screen, SIDEBAR);
  screen.after(FRAME * 2);
  let left = page(&mut screen).0;
  presses(&mut screen, "title-bar-changes");
  screen.after(FRAME * 2);
  let now = page(&mut screen);
  assert!(
    now.0 < left && now.0 > 8.0 && is_between(now.1, 1000.0, 1528.0),
    "{now:?}"
  );
  screen.after(TAKES_A_PLACE);
  screen.after(Duration::ZERO);
  assert_eq!(page(&mut screen), (8.0, 1000.0));

  // Without room for the sidebar the pane takes its place, in one go.
  let mut screen = held(&stage, 1180);
  presses(&mut screen, "title-bar-changes");
  screen.after(LONG_ENOUGH);
  let now = page(&mut screen);
  assert!(
    is_between(now.0, 8.0, 268.0) && is_between(now.1, 684.0, 1172.0),
    "{now:?}"
  );
  screen.after(TAKES_A_PLACE);
  screen.after(Duration::ZERO);
  assert_eq!(page(&mut screen), (8.0, 684.0));
}

#[test]
fn sliding_ends_and_draws_no_frame_more() {
  const SECOND: Duration = Duration::from_secs(1);
  let stage = Stage::drawn();
  let mut screen = held(&stage, SIZE.0);
  screen.draws_in(SECOND);
  for button in [SIDEBAR, DETAILS, "title-bar-changes", "title-bar-changes"] {
    screen.click(button);
    let frames = screen.draws_in(SECOND);
    assert!(frames > 8, "{button}: {frames}");
    assert_eq!(screen.draws_in(SECOND), 0, "{button}");
  }
}

#[test]
fn sliding_is_nothing_from_one_pane_to_another() {
  let stage = Stage::drawn();
  let mut screen = held(&stage, SIZE.0);
  let side = screen.desk.side.clone();
  side.open(CHANGES);
  screen.rest();
  let before = (page(&mut screen), screen.bounds("place-of-panes"));
  side.open(Pane::File {
    path: "src/error.rs".to_owned(),
  });
  for _ in 0..4 {
    screen.after(FRAME);
    assert_eq!((page(&mut screen), screen.bounds("place-of-panes")), before);
    assert!(screen.is_there("place-of-panes"));
  }
}

#[test]
fn sliding_over_the_page_moves_nothing_in_it() {
  let stage = Stage::drawn();
  for (width, button, over) in [
    (800, SIDEBAR, "sidebar-over"),
    (800, DETAILS, "details-over"),
    (800, "title-bar-changes", "place-of-panes"),
  ] {
    let mut screen = held(&stage, width);
    let before = (page(&mut screen), screen.bounds("message-text"));
    let closed = faded(&screen);
    screen.click(button);
    screen.rest();
    let open = faded(&screen);
    screen.click(button);
    screen.rest();
    assert_eq!(faded(&screen), closed, "{over}");
    presses(&mut screen, button);
    screen.after(OPENS / 4);
    let coming = faded(&screen);
    assert!(coming != open && coming != closed, "{over} comes: {coming:?}");
    assert_eq!((page(&mut screen), screen.bounds("message-text")), before, "{over}");
    screen.after(OPENS);
    assert_eq!(faded(&screen), open, "{over} is there");
    presses(&mut screen, button);
    assert!(!screen.is_there(over), "{over}");
    screen.after(FRAME);
    let going = faded(&screen);
    assert!(going != open && going != closed, "{over} goes: {going:?}");
    assert_eq!((page(&mut screen), screen.bounds("message-text")), before, "{over}");
    screen.after(GOES);
    screen.after(FRAME);
    assert_eq!(faded(&screen), closed, "{over} has gone");
  }
}

#[test]
fn sliding_is_none_where_all_is_there_at_once() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.hold_still();
  screen.desk.side.open(CHANGES);
  screen.rest();
  let with_pane = page(&mut screen);
  screen.desk.places.go(Place::Chat(PARSER));
  screen.after(Duration::ZERO);
  screen.open(PARSER);
  screen.after(Duration::ZERO);
  let there = page(&mut screen);
  assert_ne!(there, with_pane, "the pane was of the other one");
  screen.rest();
  assert_eq!(page(&mut screen), there, "another chat");

  screen.desk.side.open(CHANGES);
  screen.rest();
  screen.desk.places.go(Place::Settings(Page::General));
  screen.after(Duration::ZERO);
  let there = page(&mut screen);
  screen.rest();
  assert_eq!((page(&mut screen), there.1), (there, 1528.0), "the settings");

  screen.desk.places.go(Place::Chat(PARSER));
  screen.rest();
  screen.resize(900, 760);
  screen.after(Duration::ZERO);
  let there = page(&mut screen);
  screen.rest();
  assert_eq!(page(&mut screen), there, "a narrower window");
  screen.resize(SIZE.0, SIZE.1);
  screen.desk.side.close(&CHANGES);
  screen.rest();
  for button in [DETAILS, SIDEBAR] {
    screen.resize(SIZE.0 - 10, SIZE.1);
    screen.after(Duration::ZERO);
    screen.resize(SIZE.0, SIZE.1);
    presses(&mut screen, button);
    let middle = middle_of_box(&mut screen);
    screen.after(FRAME * 2);
    assert_ne!(middle_of_box(&mut screen), middle, "{button}: it slides again");
  }
  screen.resize(1400, 760);
  screen.after(Duration::ZERO);
  assert_eq!(page(&mut screen).0, 8.0, "a window that changes while it slides");
}

#[test]
fn sliding_is_none_with_less_motion() {
  let stage = Stage::drawn();
  let mut screen = held(&stage, SIZE.0);
  screen.reduce_motion();
  for (button, then) in [
    (SIDEBAR, (8.0, 1528.0)),
    ("title-bar-changes", (8.0, 1000.0)),
    (SIDEBAR, (268.0, 1000.0)),
    ("title-bar-changes", (268.0, 1528.0)),
  ] {
    screen.click(button);
    assert_eq!(page(&mut screen), then, "{button}");
  }
  presses(&mut screen, SIDEBAR);
  assert_eq!(letters_between(&screen, (0.0, 8.0)), 0);
  screen.resize(800, 760);
  screen.rest();
  screen.click(SIDEBAR);
  let at_once = faded(&screen);
  assert!(screen.is_there("sidebar-over"));
  screen.rest();
  assert_eq!(faded(&screen), at_once);
}

#[test]
fn sliding_also_moves_the_page_of_the_settings_and_takes_presses_on_its_way() {
  let stage = Stage::drawn();
  let mut screen = held(&stage, SIZE.0);
  screen.desk.places.go(Place::Settings(Page::General));
  screen.rest();
  presses(&mut screen, SIDEBAR);
  screen.after(LONG_ENOUGH);
  assert!(is_between(page(&mut screen).0, 8.0, 268.0));
  presses(&mut screen, SIDEBAR);
  screen.after(LONG_ENOUGH);
  let servers = screen.bounds("settings-servers");
  let on_it = (servers.x + servers.width - 6.0, servers.center().1);
  screen.click_at(on_it.0, on_it.1, MouseButton::Left, 1);
  assert_eq!(
    screen.desk.places.now().get_untracked(),
    Place::Settings(Page::Servers),
    "no press is lost to it"
  );
}

#[test]
fn sliding_stands_still_without_a_runner() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  loses_the_runner(&mut screen);
  screen.hold_still();
  presses(&mut screen, SIDEBAR);
  screen.after(LONG_ENOUGH);
  assert!(is_between(page(&mut screen).0, 8.0, 268.0));
  screen.rest();
  assert_eq!(page(&mut screen).0, 8.0);
}

/// By their own ids, for what is in view of a list changes with it.
fn rows(screen: &mut Screen<'_>) -> Vec<(String, f32, f32)> {
  let lines = super::lines(screen);
  let ids = screen.ids("step-");
  let rows = ids.into_iter().map(|id| {
    let bounds = screen.bounds(&id);
    (id, bounds.y, bounds.width)
  });
  rows
    .filter(|(_, y, _)| *y >= lines.y && *y < lines.y + lines.height)
    .collect()
}

#[test]
fn sliding_wraps_the_text_once_and_keeps_the_line_one_reads() {
  let stage = Stage::drawn();
  for from_the_end in [0.0, 300.0] {
    let mut screen = Screen::on(&stage);
    screen.resize(1100, 500);
    screen.open(CSV);
    screen.settle();
    screen.scroll("lines-in-sight", -from_the_end);
    screen.settle();
    screen.hold_still();
    let before = rows(&mut screen);
    assert!(!before.is_empty());
    presses(&mut screen, "title-bar-changes");
    let first = rows(&mut screen);
    let mut frames = Vec::new();
    for _ in 0..16 {
      screen.after(FRAME);
      frames.push(rows(&mut screen));
    }
    for frame in &frames {
      assert_eq!(frame, &first, "{from_the_end}: it has wrapped already");
    }
    if from_the_end > 0.0 {
      let stays = |(id, y, _): &&(String, f32, f32)| {
        let now = first.iter().find(|(own, ..)| own == id);
        now.is_some_and(|(_, now, _)| (now - y).abs() < 1.0)
      };
      assert!(before.iter().any(|row| stays(&row)), "{before:?}, then {first:?}");
    } else {
      assert!(!screen.is_there("to-the-end"), "it stays at the end");
    }
  }
}

#[test]
fn sliding_takes_a_page_of_the_browser_along() {
  let stage = Stage::with(scene::world_with(scene::csv_server_runs()));
  let mut screen = held(&stage, SIZE.0);
  let times = Url::parse("http://localhost:8080/").unwrap();
  screen.desk.show_beside(&times);
  screen.after(Duration::ZERO);
  let wide = screen.bounds("browser-page").width;
  for _ in 0..4 {
    screen.after(FRAME);
    let (shown, ends) = (screen.bounds("browser-page"), page(&mut screen).1);
    assert_eq!(shown.width, wide, "it is not drawn anew for another size");
    assert!(shown.x >= ends, "it lies over the chat");
  }
  screen.rest();
  screen.click("title-bar-details");
  screen.rest();
  screen.key("Esc");
  screen.rest();
  screen.click("close-browser");
  screen.after(LONG_ENOUGH);
  let ends = page(&mut screen).1;
  assert!(is_between(ends, 1000.0, 1528.0), "{ends}");
  assert!(letters_between(&screen, (ends + 8.0, SIZE.0 as f32)) > 0);
  screen.rest();
  assert_eq!(stage.web().pages().len(), 1, "the page goes on");
}
