use std::time::Duration;

use lurq::app::events::MouseButton;
use lurq::layout::render_list::RectCmd;
use lurq::node::color::Color;
use serde_json::Value;
use simpleharness::place::{Page, Pane, Place, Side};
use simpleharness_link::approval::{Approval, Need};
use simpleharness_link::chat::Question;
use simpleharness_link::turn::ToolCall;
use simpleharness_ui::motion::{FOLDS, GOES, OPENS, TAKES_A_PLACE};
use simpleharness_ui::sidebar;
use url::Url;

use super::{CHANGES, at, loses_the_runner};
use crate::support::conversation::who;
use crate::support::scene::{self, CSV, PARSER};
use crate::support::screen::{SIZE, Screen};
use crate::support::stage::Stage;

const SIDEBAR: &str = "title-bar-sidebar";
const DETAILS: &str = "title-bar-details";
const FRAME: Duration = Duration::from_millis(16);
/// Wide enough for the cards or for a pane, but not for both.
const EITHER: u32 = 1340;
const LONG_ENOUGH: Duration = Duration::from_millis(48);

fn held(stage: &Stage, width: u32) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.resize(width, SIZE.1);
  screen.open(CSV);
  screen.desk.side.open(CHANGES);
  screen.desk.side.put_away();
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

fn faded(screen: &Screen<'_>) -> Vec<f32> {
  let list = screen.drawn();
  let mut faded: Vec<f32> = list.layers.iter().map(|layer| layer.opacity).collect();
  faded.retain(|seen| *seen > 0.0 && *seen < 1.0);
  faded.sort_by(f32::total_cmp);
  faded.dedup();
  faded
}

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

  let mut screen = held(&stage, SIZE.0);
  presses(&mut screen, SIDEBAR);
  screen.after(LONG_ENOUGH);
  screen.picture_of_a_moment("sliding-sidebar");
}

#[test]
fn sliding_brings_a_pane_from_the_right_over_the_cards() {
  let stage = Stage::drawn();
  let mut screen = held(&stage, EITHER);
  let cards = screen.bounds("place-of-details");
  presses(&mut screen, "title-bar-panes");
  let begins = screen.bounds("place-of-panes");
  assert_eq!((begins.x, begins.width), (EITHER as f32, 400.0));
  let mut before = page(&mut screen).1;
  for _ in 0..4 {
    screen.after(FRAME);
    let (pane, ends) = (screen.bounds("place-of-panes"), page(&mut screen).1);
    assert_eq!((pane.width, pane.x), (400.0, ends + 8.0));
    assert!(ends <= before, "{ends} after {before}");
    before = ends;
  }
  assert!(is_between(before, 924.0, 1332.0), "{before}");
  if before > cards.x + 20.0 {
    assert!(letters_between(&screen, (cards.x, before)) > 0, "the cards stay there");
  }
  screen.after(TAKES_A_PLACE);
  screen.after(Duration::ZERO);
  assert_eq!(at(&mut screen, "place-of-panes"), Some((932.0, 1332.0)));

  presses(&mut screen, "title-bar-panes");
  assert!(!screen.is_there("place-of-panes"));
  assert_eq!(page(&mut screen).1, 924.0);
  screen.after(LONG_ENOUGH);
  let ends = page(&mut screen).1;
  assert!(is_between(ends, 924.0, 1332.0), "{ends}");
  let seen = letters_between(&screen, (ends + 8.0, EITHER as f32));
  assert!(seen > 10, "it is still seen: {seen}");
  let coming = screen.bounds("place-of-details");
  assert!(
    (coming.x - cards.x).abs() < 1.0 || coming.x + 300.0 > ends,
    "{coming:?}"
  );
  screen.after(TAKES_A_PLACE);
  screen.after(Duration::ZERO);
  assert_eq!(page(&mut screen).1, 1332.0);
  assert_eq!(screen.bounds("place-of-details"), cards);

  let mut screen = held(&stage, EITHER);
  presses(&mut screen, "title-bar-panes");
  screen.after(LONG_ENOUGH);
  screen.picture_of_a_moment("sliding-pane");
}

#[test]
fn sliding_takes_the_cards_along_where_a_pane_has_room_beside_them() {
  let stage = Stage::drawn();
  let mut screen = held(&stage, SIZE.0);
  for (from, to) in [(1528.0, 1120.0), (1120.0, 1528.0)] {
    presses(&mut screen, "title-bar-panes");
    for passed in [Duration::ZERO, LONG_ENOUGH] {
      screen.after(passed);
      let ends = page(&mut screen).1;
      assert_eq!(at(&mut screen, "place-of-details"), Some((ends - 300.0, ends)));
      assert!(passed.is_zero() || is_between(ends, from, to), "{ends}");
    }
    screen.after(TAKES_A_PLACE);
    screen.after(Duration::ZERO);
    assert_eq!(page(&mut screen).1, to);
    assert_eq!(at(&mut screen, "place-of-details"), Some((to - 300.0, to)));
  }
}

#[test]
fn sliding_turns_round_from_where_it_is() {
  let stage = Stage::drawn();
  let mut screen = held(&stage, SIZE.0);
  for (button, at_rest) in [(SIDEBAR, page(&mut screen)), ("title-bar-panes", page(&mut screen))] {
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
  presses(&mut screen, "title-bar-panes");
  screen.after(FRAME * 2);
  let now = page(&mut screen);
  assert!(
    now.0 < left && now.0 > 8.0 && is_between(now.1, 1120.0, 1528.0),
    "{now:?}"
  );
  screen.after(TAKES_A_PLACE);
  screen.after(Duration::ZERO);
  assert_eq!(page(&mut screen), (8.0, 1120.0));

  // Without room for the sidebar the pane takes its place, in one go.
  let mut screen = held(&stage, 1000);
  presses(&mut screen, "title-bar-panes");
  screen.after(LONG_ENOUGH);
  let now = page(&mut screen);
  assert!(
    is_between(now.0, 8.0, 268.0) && is_between(now.1, 584.0, 992.0),
    "{now:?}"
  );
  screen.after(TAKES_A_PLACE);
  screen.after(Duration::ZERO);
  assert_eq!(page(&mut screen), (8.0, 584.0));
}

#[test]
fn sliding_ends_and_draws_no_frame_more() {
  const SECOND: Duration = Duration::from_secs(1);
  let stage = Stage::drawn();
  let mut screen = held(&stage, SIZE.0);
  screen.draws_in(SECOND);
  for button in [SIDEBAR, DETAILS, "title-bar-panes", "title-bar-panes"] {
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
    (700, SIDEBAR, "sidebar-over"),
    (700, DETAILS, "details-over"),
    (700, "title-bar-panes", "place-of-panes"),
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
  screen.resize(1340, 760);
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
    ("title-bar-panes", (8.0, 1120.0)),
    (SIDEBAR, (268.0, 1120.0)),
    ("title-bar-panes", (268.0, 1528.0)),
  ] {
    screen.click(button);
    assert_eq!(page(&mut screen), then, "{button}");
  }
  presses(&mut screen, SIDEBAR);
  assert_eq!(letters_between(&screen, (0.0, 8.0)), 0);
  screen.resize(700, 760);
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
    presses(&mut screen, "title-bar-panes");
    let first = rows(&mut screen);
    let ends = end_of_lines(&mut screen);
    for _ in 0..16 {
      screen.after(FRAME);
      let (now, down) = (rows(&mut screen), end_of_lines(&mut screen) - ends);
      // At the end the text goes along with the line of the changes, which leaves below it.
      let down = if from_the_end > 0.0 { 0.0 } else { down };
      for (id, y, width) in &first {
        let row = (id.clone(), y + down, *width);
        assert!(
          now.contains(&row),
          "{from_the_end}: {row:?} has wrapped already, now {now:?}"
        );
      }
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

fn end_of_lines(screen: &mut Screen<'_>) -> f32 {
  let lines = screen.bounds("lines-in-sight");
  lines.y + lines.height
}

struct Paper {
  begins: f32,
  width: f32,
  seen_from: f32,
}

fn paper_of_page(screen: &Screen<'_>) -> Option<Paper> {
  let paper = Color::new(252, 252, 250, 255);
  let list = screen.drawn();
  let is_page = |rect: &&RectCmd| rect.color == paper && rect.height > 100.0;
  let page = list.rects.iter().find(is_page)?;
  let (from, to) = match page.clip.active {
    true => (page.clip.x, page.clip.x + page.clip.width),
    false => (0.0, f32::INFINITY),
  };
  let seen_from = page.x.max(from).max(0.0);
  let seen_to = (page.x + page.width).min(to).min(EITHER as f32);
  (seen_to > seen_from).then_some(Paper {
    begins: page.x,
    width: page.width,
    seen_from,
  })
}

#[track_caller]
fn is_drawn_whole(
  paper: Option<Paper>,
  chat_ends: f32,
  wide: f32,
  before: Option<f32>,
  goes_on: impl Fn(f32, f32) -> bool,
) -> f32 {
  let paper = paper.expect("the page is drawn in each frame");
  assert_eq!(paper.width, wide, "it is not drawn anew for another size");
  assert!(paper.seen_from >= chat_ends, "it lies over the chat");
  assert!(
    before.is_none_or(|before| goes_on(paper.begins, before)),
    "{before:?}, then {}",
    paper.begins
  );
  paper.begins
}

type Stands = ((f32, f32), [Option<(f32, f32)>; 2], (f32, f32));

fn stands(screen: &mut Screen<'_>) -> Stands {
  let sides = ["place-of-sidebar", "place-of-details"].map(|side| at(screen, side));
  let lines = super::lines(screen);
  (page(screen), sides, (lines.x, lines.width))
}

#[track_caller]
fn stays(screen: &mut Screen<'_>, before: Stands, what: &str) {
  for _ in 0..16 {
    assert_eq!(stands(screen), before, "{what}");
    screen.after(FRAME);
  }
  screen.rest();
  assert_eq!(stands(screen), before, "{what}");
}

pub fn wants_to_edit(stage: &Stage) -> Pane {
  let call = ToolCall {
    id: "e1".to_owned(),
    tool: "edit_file".to_owned(),
    arguments: Value::Null,
  };
  let change = Need::Change {
    path: "src/import/csv.rs".to_owned(),
    outside: false,
    special: None,
  };
  let edit = Approval {
    call,
    needs: vec![change],
    changes: vec![scene::loop_change()],
    offers: Vec::new(),
  };
  let question = stage.chat(CSV, |chat| chat.asks(who("Codex"), Question::Approval(edit)));
  Pane::Proposed { question }
}

fn held_with_a_narrow_window(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.resize(760, 760);
  screen.open(CSV);
  screen.settle();
  screen.hold_still();
  screen
}

fn has_a_change_from_a_wider_window(screen: &mut Screen<'_>) -> Pane {
  screen.resize(1200, 760);
  let change = wants_to_edit(screen.stage);
  screen.until("the change is there", |screen| screen.desk.side.is_open(&change));
  screen.resize(760, 760);
  screen.rest();
  change
}

#[test]
fn sliding_moves_nothing_for_a_change_that_has_no_room_beside_the_chat() {
  let stage = Stage::drawn();
  let mut screen = held_with_a_narrow_window(&stage);
  let before = stands(&mut screen);
  let change = wants_to_edit(&stage);
  let waits =
    |screen: &mut Screen<'_>| screen.said("title-bar-panes", "a11y_description").as_deref() == Some("Needs you");
  screen.until("the change waits", waits);
  stays(&mut screen, before, "it waits");
  assert!(!screen.is_there("place-of-panes") && !screen.desk.side.is_open(&change));
  screen.picture("sliding-change-waits");
}

#[test]
fn sliding_moves_nothing_for_a_change_that_opened_by_itself_in_a_wider_window() {
  let stage = Stage::drawn();
  let mut screen = held_with_a_narrow_window(&stage);
  let before = stands(&mut screen);
  assert_eq!(before.1.map(|side| side.is_some()), [false, true]);

  let change = has_a_change_from_a_wider_window(&mut screen);
  stays(&mut screen, before, "it is there");
  assert!(screen.is_there("place-of-panes"));
  screen.picture_of_a_moment("sliding-change-beside-details");
  presses(&mut screen, DETAILS);
  assert!(screen.is_there("details-over"), "one would not see them below the pane");
  assert_eq!(page(&mut screen), before.0);
  screen.rest();
  presses(&mut screen, DETAILS);
  screen.rest();
  screen.desk.side.close(&change);
  screen.after(Duration::ZERO);
  stays(&mut screen, before, "it closes");
  assert!(!screen.is_there("place-of-panes"));
}

#[test]
fn sliding_moves_nothing_for_a_pane_that_takes_the_place_of_another_over_the_chat() {
  let helpers = Pane::Helpers { helper: None };
  let stage = Stage::drawn();
  let mut screen = held_with_a_narrow_window(&stage);
  let before = stands(&mut screen);
  let change = has_a_change_from_a_wider_window(&mut screen);
  presses(&mut screen, DETAILS);
  screen.rest();
  presses(&mut screen, "helpers");
  assert!(screen.desk.side.is_open(&helpers) && !screen.desk.side.is_open(&change));
  stays(&mut screen, before, "chosen in the details");
  screen.desk.side.open(CHANGES);
  screen.after(Duration::ZERO);
  stays(&mut screen, before, "one more");
  screen.desk.side.close(&CHANGES);
  screen.after(Duration::ZERO);
  stays(&mut screen, before, "the one from before");
  screen.desk.side.put_away();
  screen.after(Duration::ZERO);
  stays(&mut screen, before, "all is put away");
  assert!(!screen.is_there("place-of-panes"));

  let stage = Stage::drawn();
  let mut screen = held_with_a_narrow_window(&stage);
  screen.desk.side.open(CHANGES);
  screen.rest();
  let opened = stands(&mut screen);
  assert_eq!(opened.1, [None, None], "the person has opened it");
  let change = wants_to_edit(&stage);
  screen.until("the next is there", |screen| screen.is_there("tab-proposed"));
  assert!(screen.desk.side.is_open(&CHANGES));
  stays(&mut screen, opened, "a change waits behind");
  screen.desk.side.close(&CHANGES);
  screen.after(Duration::ZERO);
  assert!(screen.desk.side.is_open(&change));
  stays(&mut screen, opened, "what was there before is closed");
}

#[test]
fn sliding_takes_a_page_of_the_browser_along() {
  let stage = Stage::with(scene::world_with(scene::csv_server_runs()));
  let mut screen = held(&stage, EITHER);
  screen.desk.side.close(&CHANGES);
  let times = Url::parse("http://localhost:8080/").unwrap();
  screen.desk.show_beside(&times);
  screen.after(Duration::ZERO);
  let wide = screen.bounds("played-page").width;
  screen.after(FRAME);
  let mut before = None;
  for _ in 0..8 {
    screen.after(FRAME);
    let (page, seen) = (paper_of_page(&screen), page(&mut screen));
    before = Some(is_drawn_whole(page, seen.1, wide, before, |now, before| now <= before));
  }
  screen.rest();
  let there = paper_of_page(&screen).expect("the page is drawn");
  assert!(there.begins + wide <= EITHER as f32, "all of it is in the window");
  screen.click("title-bar-details");
  screen.rest();
  screen.key("Esc");
  screen.rest();
  screen.click("close-panes");
  let mut before = None;
  for _ in 0..8 {
    screen.after(FRAME);
    let (page, seen) = (paper_of_page(&screen), page(&mut screen));
    before = Some(is_drawn_whole(page, seen.1, wide, before, |now, before| now >= before));
  }
  screen.rest();
  assert!(paper_of_page(&screen).is_none(), "it has gone");
  assert_eq!(stage.web().pages().len(), 1, "the page goes on");
}

#[test]
fn sliding_is_none_from_a_page_to_another_tab_and_back() {
  let stage = Stage::with(scene::world_with(scene::csv_server_runs()));
  let mut screen = held(&stage, EITHER);
  screen.desk.show_beside(&Url::parse("http://localhost:8080/").unwrap());
  screen.rest();
  let there = screen.bounds("played-page");
  for _ in 0..2 {
    screen.desk.side.goes_to(CHANGES);
    screen.after(Duration::ZERO);
    assert!(paper_of_page(&screen).is_none(), "nothing of it shows through");
    screen.desk.side.goes_to(Pane::Browser);
    screen.after(Duration::ZERO);
    assert!(paper_of_page(&screen).is_some());
    assert_eq!(screen.bounds("played-page"), there, "it is there at once");
  }
}

const LINE: &str = "changes-line";
const HIGH: f32 = 28.0;

fn a_file() -> Pane {
  Pane::File {
    path: "src/import/csv.rs".to_owned(),
  }
}

fn room_of_line(screen: &mut Screen<'_>) -> f32 {
  let (lines, message) = (screen.bounds("lines-in-sight"), screen.bounds("message"));
  message.y - lines.y - lines.height
}

fn does(screen: &mut Screen<'_>, does: impl FnOnce(&Side)) {
  let side = screen.desk.side.clone();
  does(&side);
  screen.turn();
  screen.after(Duration::ZERO);
}

#[track_caller]
fn has_line_at_once(screen: &mut Screen<'_>, high: f32, what: &str) {
  assert_eq!(room_of_line(screen), high, "{what}");
  screen.after(FRAME);
  assert_eq!(room_of_line(screen), high, "{what}, a frame later");
  screen.rest();
  assert_eq!(room_of_line(screen), high, "{what}, at the end");
  assert_eq!(screen.is_there(LINE), high > 0.0, "{what}");
}

#[test]
fn sliding_takes_the_line_of_the_changes_along() {
  let stage = Stage::drawn();
  let mut screen = held(&stage, EITHER);
  let message = screen.bounds("message-text").y;
  for (is_open, from, to) in [(true, 0.0, HIGH), (false, HIGH, 0.0)] {
    let begins = page(&mut screen).1;
    does(&mut screen, |side| match is_open {
      true => side.open(a_file()),
      false => side.put_away(),
    });
    assert_eq!(room_of_line(&mut screen), from, "it only begins");
    assert_eq!(screen.is_there(LINE), is_open, "what leaves takes no press");
    let ends = if is_open { 924.0 } else { 1332.0 };
    for _ in 0..4 {
      screen.after(TAKES_A_PLACE / 8);
      let of_line = (room_of_line(&mut screen) - from) / (to - from);
      let of_pane = (page(&mut screen).1 - begins) / (ends - begins);
      assert!((of_line - of_pane).abs() < 0.05, "{of_line} beside {of_pane}");
      assert_eq!(screen.bounds("message-text").y, message);
      assert!(!screen.is_there("to-the-end"), "it stays at the end");
    }
    let half = room_of_line(&mut screen);
    assert!(is_between(half, 0.0, HIGH), "{half} after half the time");
    screen.after(TAKES_A_PLACE / 2);
    assert_eq!(room_of_line(&mut screen), to);
    screen.after(Duration::ZERO);
    assert_eq!((room_of_line(&mut screen), page(&mut screen).1), (to, ends));
  }
  does(&mut screen, |side| side.open(a_file()));
  screen.after(LONG_ENOUGH);
  screen.picture_of_a_moment("sliding-line-of-changes");
}

#[test]
fn sliding_ends_with_the_line_of_the_changes_and_draws_no_frame_more() {
  const SECOND: Duration = Duration::from_secs(1);
  let stage = Stage::drawn();
  let mut screen = held(&stage, 1080);
  // In the sidebar the ring of a chat turns in which an agent works.
  presses(&mut screen, SIDEBAR);
  screen.draws_in(SECOND);
  for (is_open, high) in [(true, HIGH), (false, 0.0)] {
    does(&mut screen, |side| match is_open {
      true => side.open(a_file()),
      false => side.put_away(),
    });
    let frames = screen.draws_in(SECOND);
    assert!(frames > 8, "open: {is_open}: {frames}");
    assert_eq!(room_of_line(&mut screen), high);
    assert_eq!(screen.draws_in(SECOND), 0, "open: {is_open}");
  }
}

#[test]
fn sliding_turns_the_line_of_the_changes_round_where_it_is() {
  let stage = Stage::drawn();
  let mut screen = held(&stage, EITHER);
  does(&mut screen, |side| side.open(a_file()));
  screen.after(LONG_ENOUGH);
  let before = room_of_line(&mut screen);
  assert!(is_between(before, 0.0, HIGH), "{before}");
  does(&mut screen, |side| side.put_away());
  assert_eq!(room_of_line(&mut screen), before);
  screen.after(FRAME);
  let folding = room_of_line(&mut screen);
  assert!(folding < before, "{folding} from {before}");
  does(&mut screen, |side| side.open(a_file()));
  assert_eq!(room_of_line(&mut screen), folding);
  screen.after(TAKES_A_PLACE);
  assert_eq!(room_of_line(&mut screen), HIGH);
}

#[test]
fn sliding_takes_no_press_on_the_line_of_the_changes_as_it_leaves() {
  let stage = Stage::drawn();
  let mut screen = held(&stage, EITHER);
  does(&mut screen, |side| side.open(a_file()));
  screen.rest();
  does(&mut screen, |side| side.put_away());
  screen.after(FRAME);
  let (lines, high) = (screen.bounds("lines-in-sight"), room_of_line(&mut screen));
  assert!(high > 4.0, "{high}");
  let at = (screen.bounds("message").x + 30.0, lines.y + lines.height + 3.0);
  screen.click_at(at.0, at.1, MouseButton::Left, 1);
  screen.rest();
  assert!(!screen.desk.side.is_open(&CHANGES));
}

#[test]
fn sliding_moves_the_line_of_the_changes_only_where_it_comes_or_goes() {
  let stage = Stage::drawn();
  let mut screen = held(&stage, EITHER);
  for is_open in [true, false] {
    does(&mut screen, |side| match is_open {
      true => side.open(CHANGES),
      false => side.put_away(),
    });
    for _ in 0..16 {
      assert_eq!(
        room_of_line(&mut screen),
        0.0,
        "the changes say it, and the cards do, open: {is_open}"
      );
      screen.after(FRAME);
    }
  }
  does(&mut screen, |side| side.details().set(false));
  screen.after(TAKES_A_PLACE / 4);
  let coming = room_of_line(&mut screen);
  assert!(is_between(coming, 0.0, HIGH), "{coming}");
  screen.rest();
  does(&mut screen, |side| side.open(a_file()));
  for _ in 0..16 {
    assert_eq!(room_of_line(&mut screen), HIGH, "no cards were covered");
    screen.after(FRAME);
  }
}

#[test]
fn sliding_takes_the_line_of_the_changes_along_with_a_pane_over_the_chat() {
  let stage = Stage::drawn();
  let mut screen = held(&stage, 700);
  assert_eq!(room_of_line(&mut screen), HIGH);
  for (is_open, lasts, to) in [(true, OPENS, 0.0), (false, GOES, HIGH)] {
    does(&mut screen, |side| match is_open {
      true => side.open(CHANGES),
      false => side.put_away(),
    });
    assert_eq!(room_of_line(&mut screen), HIGH - to);
    screen.after(lasts / 4);
    let now = room_of_line(&mut screen);
    assert!(is_between(now, 0.0, HIGH), "{now}");
    screen.after(lasts * 3 / 4);
    assert_eq!(room_of_line(&mut screen), to);
  }
  assert_eq!(screen.seen(LINE), 1.0, "its words are there with the room");
}

fn words_of_line(screen: &mut Screen<'_>) -> f32 {
  let (lines, message) = (screen.bounds("lines-in-sight"), screen.bounds("message"));
  let list = screen.drawn();
  let letters = list.glyphs.iter().filter(|glyph| {
    (message.x..message.x + message.width).contains(&glyph.x) && (lines.y + lines.height..message.y).contains(&glyph.y)
  });
  let seen = letters.map(|glyph| {
    let around = list.layers.iter();
    let around = around.filter(|layer| (layer.start_order..layer.end_order).contains(&glyph.order));
    glyph.color[3] * around.map(|layer| layer.opacity).product::<f32>()
  });
  seen.fold(0.0, f32::max)
}

#[test]
fn sliding_fades_the_line_of_the_changes_that_its_chat_came_with() {
  let stage = Stage::drawn();
  for width in [700, 1000] {
    let mut screen = Screen::on(&stage);
    screen.resize(width, SIZE.1);
    screen.settle();
    screen.hold_still();
    screen.open(CSV);
    screen.rest();
    assert_eq!((room_of_line(&mut screen), words_of_line(&mut screen)), (HIGH, 1.0));
    does(&mut screen, |side| side.open(CHANGES));
    let mut before = 1.0;
    for _ in 0..2 {
      screen.after(FRAME);
      let seen = words_of_line(&mut screen);
      assert!(seen > 0.0 && seen < before, "{width}: {seen} after {before}");
      before = seen;
    }
    screen.rest();
    assert_eq!((room_of_line(&mut screen), words_of_line(&mut screen)), (0.0, 0.0));
  }
}

#[test]
fn sliding_brings_the_line_of_the_first_change_in_its_own_time() {
  let stage = Stage::drawn();
  let mut screen = held(&stage, 740);
  let files = screen.desk.known.shown().get_untracked().files.clone();
  let changed = files.get_untracked();
  for (now, lasts, to) in [(Default::default(), FOLDS, 0.0), (changed, OPENS, HIGH)] {
    files.set(now);
    screen.turn();
    screen.after(Duration::ZERO);
    assert_eq!(room_of_line(&mut screen), HIGH - to);
    screen.after(lasts / 4);
    let now = room_of_line(&mut screen);
    assert!(is_between(now, 0.0, HIGH), "{now}");
    screen.after(lasts * 3 / 4);
    assert_eq!(room_of_line(&mut screen), to);
  }
}

#[test]
fn sliding_leaves_the_lines_that_one_reads_as_the_line_of_the_changes_comes() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.resize(EITHER, 500);
  screen.open(CSV);
  screen.settle();
  screen.scroll("lines-in-sight", -300.0);
  screen.settle();
  screen.hold_still();
  for is_open in [true, false] {
    does(&mut screen, |side| match is_open {
      true => side.open(a_file()),
      false => side.put_away(),
    });
    let first = rows(&mut screen);
    assert!(!first.is_empty());
    let high = if is_open { HIGH } else { 0.0 };
    assert_eq!(room_of_line(&mut screen), high, "it is there at once");
    for _ in 0..16 {
      screen.after(FRAME);
      assert_eq!(rows(&mut screen), first);
    }
  }
}

#[test]
fn sliding_has_the_line_of_the_changes_at_once_with_its_chat_and_window() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.resize(EITHER, SIZE.1);
  screen.hold_still();
  screen.desk.side.details().set(false);
  screen.rest();
  screen.open(CSV);
  screen.after(Duration::ZERO);
  has_line_at_once(&mut screen, HIGH, "a chat that is opened");
  screen.open(PARSER);
  screen.rest();
  screen.open(CSV);
  screen.after(Duration::ZERO);
  has_line_at_once(&mut screen, HIGH, "another chat");

  does(&mut screen, |side| side.details().set(true));
  screen.rest();
  assert_eq!(room_of_line(&mut screen), 0.0);
  screen.resize(900, SIZE.1);
  screen.after(Duration::ZERO);
  has_line_at_once(&mut screen, HIGH, "a window without room for the cards");
  screen.resize(EITHER, SIZE.1);
  screen.after(Duration::ZERO);
  has_line_at_once(&mut screen, 0.0, "a window with room for them");

  screen.reduce_motion();
  does(&mut screen, |side| side.open(a_file()));
  has_line_at_once(&mut screen, HIGH, "less motion");
  does(&mut screen, |side| side.put_away());
  has_line_at_once(&mut screen, 0.0, "less motion, closed");
}
