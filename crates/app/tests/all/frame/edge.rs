use std::time::Duration;

use lurq::app::events::MouseButton;
use lurq::layout::quad::QuadContent;
use lurq::node::CursorIcon;
use serde_json::json;
use simpleharness::place::{Page, Pane, Place};
use simpleharness_link::approval::Approval;
use simpleharness_link::chat::Question;
use simpleharness_link::messages::Ask;
use simpleharness_link::turn::ToolCall;

use super::{CHANGES, at, lines};
use crate::support::conversation::who;
use crate::support::scene::{self, CSV, PARSER};
use crate::support::screen::{SIZE, Screen};
use crate::support::stage::Stage;

const EDGE: &str = "edge-of-panes";
const RIGHT: f32 = SIZE.0 as f32 - 8.0;

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.open(CSV);
  screen.desk.side.open(CHANGES);
  screen.settle();
  screen
}

fn wants_to_run(stage: &Stage) -> u64 {
  let run = Approval {
    call: ToolCall {
      id: "r1".to_owned(),
      tool: "run_command".to_owned(),
      arguments: json!({ "command": "cargo test" }),
    },
    needs: Vec::new(),
    changes: Vec::new(),
    offers: Vec::new(),
  };
  stage.chat(CSV, |chat| chat.asks(who("Codex"), Question::Approval(run)))
}

fn wide(screen: &mut Screen<'_>) -> f32 {
  screen.settle();
  screen.bounds("place-of-panes").width
}

fn drags(screen: &mut Screen<'_>, by: f32) {
  let (x, y) = screen.bounds(EDGE).center();
  screen.drag((x, y), (x + by, y));
}

fn is_there(screen: &mut Screen<'_>) -> [bool; 2] {
  screen.settle();
  ["place-of-sidebar", "place-of-details"].map(|part| screen.is_there(part))
}

#[test]
fn edge_of_the_pane_is_dragged_from_320_to_where_the_chat_has_440() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  for (by, comes_to, has_details) in [
    (-100.0, 500.0, true),
    (-12.0, 512.0, true),
    (-1.0, 513.0, false),
    (-550.0, 812.0, false),
    (500.0, 320.0, true),
    (150.0, 320.0, true),
  ] {
    drags(&mut screen, by);
    assert_eq!(wide(&mut screen), comes_to, "{by}");
    assert_eq!(is_there(&mut screen), [true, has_details], "{by}");
    assert_eq!(at(&mut screen, "place-of-panes"), Some((RIGHT - comes_to, RIGHT)));
    assert_eq!(at(&mut screen, "page"), Some((268.0, RIGHT - comes_to - 8.0)));
  }
  screen.double_click(EDGE);
  assert_eq!(wide(&mut screen), 400.0);
  for by in [1.0, -30.0] {
    drags(&mut screen, -100.0);
    let (x, y) = screen.bounds(EDGE).center();
    screen.drag_with_the_second_press((x, y), (x + by, y));
    assert_eq!(wide(&mut screen), 400.0, "a second press that slips by {by}");
  }
  drags(&mut screen, -10.0);
  assert_eq!(wide(&mut screen), 410.0);
}

#[test]
fn edge_of_the_pane_follows_the_pointer_and_nothing_slides() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  screen.hold_still();
  let (x, y) = screen.bounds(EDGE).center();
  screen.hold_down(EDGE);
  for to in [x - 30.0, x - 200.0, 20.0, x - 60.0, x + 40.0, x + 390.0, x + 10.0] {
    screen.hover_at(to, y);
    let width = (RIGHT - to - 4.0).clamp(320.0, 812.0);
    assert_eq!(at(&mut screen, "place-of-panes"), Some((RIGHT - width, RIGHT)), "{to}");
    assert_eq!(at(&mut screen, "page"), Some((268.0, RIGHT - width - 8.0)), "{to}");
    assert_eq!(screen.cursor(), CursorIcon::EwResize, "{to}");
  }
  screen.let_go_at(x + 10.0, y);
  screen.hover_at(x - 200.0, y);
  assert_eq!(wide(&mut screen), 390.0);
}

#[test]
fn edge_of_the_pane_is_dragged_beside_the_text_of_a_long_chat() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  screen.resize(SIZE.0, 500);
  screen.settle();
  let mut replies = screen.ids("reply-");
  let last = replies.last().expect("there is a reply").clone();
  let stood = screen.bounds(&last).y;
  screen.scroll("lines-in-sight", -150.0);
  screen.settle();
  assert_eq!(
    screen.bounds(&last).y,
    stood + 150.0,
    "the chat is longer than what one sees"
  );
  let seen = lines(&mut screen);
  replies.retain(|reply| {
    let line = screen.bounds(reply);
    line.y >= seen.y && line.y + line.height <= seen.y + seen.height
  });
  assert!(!replies.is_empty());
  let mut copied_before = None;
  for reply in replies {
    let line = screen.bounds(&reply);
    let y = line.y + 10.0;
    screen.drag((line.x + 1.0, y), (line.x + line.width - 1.0, y));
    screen.key("Ctrl+C");
    let copied = screen.copied();
    assert_ne!(copied, copied_before, "{reply} is a text to select");
    for by in [-20.0, 20.0] {
      let before = wide(&mut screen);
      let x = screen.bounds(EDGE).center().0;
      screen.drag((x, y), (x + by, y));
      assert_eq!(wide(&mut screen), before - by, "beside {copied:?}");
    }
    copied_before = copied;
  }
}

#[test]
fn edge_of_the_pane_is_dragged_over_a_page_and_back() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  screen.desk.show_beside(&"http://localhost:8080/".parse().unwrap());
  screen.settle();
  let page = screen.bounds("played-page");
  let (x, y) = screen.bounds(EDGE).center();
  assert!((page.y..page.y + page.height).contains(&y));
  let before = wide(&mut screen);
  screen.hold_down(EDGE);
  for by in [-80.0, 60.0, -40.0] {
    screen.hover_at(x + by, y);
    assert_eq!(wide(&mut screen), before - by, "{by}");
    assert_eq!(screen.cursor(), CursorIcon::EwResize, "{by}");
  }
  screen.let_go_at(x - 40.0, y);
  assert_eq!(wide(&mut screen), before + 40.0);
}

#[test]
fn edge_of_the_pane_is_let_go_of_when_the_pane_goes() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  let (x, y) = screen.bounds(EDGE).center();
  screen.hold_down(EDGE);
  screen.hover_at(x - 50.0, y);
  screen.desk.side.put_away();
  screen.settle();
  screen.hover_at(x - 90.0, y);
  screen.desk.side.open(CHANGES);
  assert_eq!(wide(&mut screen), 450.0);
  screen.hover_at(x - 120.0, y);
  assert_eq!(wide(&mut screen), 450.0);
  screen.let_go_at(x - 120.0, y);
  drags(&mut screen, -10.0);
  assert_eq!(wide(&mut screen), 460.0);
}

#[test]
fn edge_of_the_pane_moves_with_the_arrow_keys() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  while screen.focus().as_deref() != Some(EDGE) {
    screen.key("Tab");
  }
  for (key, comes_to) in [("ArrowLeft", 416.0), ("ArrowRight", 400.0), ("ArrowRight", 384.0)] {
    screen.key(key);
    assert_eq!(wide(&mut screen), comes_to, "{key}");
    assert_eq!(screen.said(EDGE, "a11y_valuenow"), Some(comes_to.to_string()));
  }
  assert_eq!(screen.focus().as_deref(), Some(EDGE));
  for (key, stops_at) in [("ArrowRight", 320.0), ("ArrowLeft", 812.0)] {
    screen.hold(key, 40);
    assert_eq!(wide(&mut screen), stops_at, "{key}");
  }
}

#[test]
fn edge_of_the_pane_is_only_there_where_it_can_be_dragged() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  assert!(screen.is_there(EDGE));
  screen.desk.side.enlarge(true);
  screen.settle();
  assert!(!screen.is_there(EDGE), "large");
  screen.desk.side.enlarge(false);
  screen.resize(783, SIZE.1);
  screen.settle();
  assert!(!screen.is_there(EDGE), "over the chat");
  screen.resize(784, SIZE.1);
  screen.settle();
  assert!(screen.is_there(EDGE));
}

#[test]
fn edge_of_the_pane_keeps_a_width_that_a_smaller_window_has_no_room_for() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  drags(&mut screen, -100.0);
  for (window, comes_to) in [
    (1300, 500.0),
    (1200, 476.0),
    (1044, 320.0),
    (1000, 500.0),
    (784, 320.0),
    (760, 400.0),
    (SIZE.0, 500.0),
  ] {
    screen.resize(window, SIZE.1);
    assert_eq!(wide(&mut screen), comes_to, "{window}");
  }

  screen.resize(1200, SIZE.1);
  screen.settle();
  drags(&mut screen, 26.0);
  assert_eq!(wide(&mut screen), 450.0, "it goes on from what one sees");
  screen.resize(SIZE.0, SIZE.1);
  assert_eq!(wide(&mut screen), 450.0);
}

#[test]
fn edge_of_the_pane_holds_for_all_chats_and_other_panes() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  drags(&mut screen, -100.0);
  let side = screen.desk.side.clone();
  side.open(Pane::Helpers { helper: None });
  assert_eq!(wide(&mut screen), 500.0);
  screen.open(PARSER);
  side.open(CHANGES);
  assert_eq!(wide(&mut screen), 500.0);
  screen.desk.places.go(Place::NewChat { project: None });
  screen.settle();
  side.open(CHANGES);
  assert_eq!(wide(&mut screen), 500.0);
  screen.desk.places.go(Place::Settings(Page::General));
  screen.open(CSV);
  assert_eq!(wide(&mut screen), 500.0);
}

#[test]
fn edge_of_the_pane_leaves_the_text_that_one_reads_where_it_is() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.resize(SIZE.0, 500);
  screen.open(CSV);
  screen.desk.side.open(CHANGES);
  screen.settle();
  screen.scroll("lines-in-sight", -300.0);
  screen.settle();
  let lines = lines(&mut screen);
  let mut ids = screen.ids("step-").into_iter();
  let read = ids
    .find(|id| screen.bounds(id).y >= lines.y)
    .expect("a step is in sight");
  let stood = screen.bounds(&read).y;
  let (x, y) = screen.bounds(EDGE).center();
  screen.hold_down(EDGE);
  for by in [-20.0, -90.0, -180.0, -400.0, -250.0, 0.0, 60.0] {
    screen.hover_at(x + by, y);
    screen.settle();
    let stands = screen.bounds(&read).y;
    assert!((stands - stood).abs() < 1.0, "{by}: {stands} and not {stood}");
  }
  screen.let_go_at(x, y);

  let mut screen = opened(&stage);
  screen.resize(SIZE.0, 500);
  screen.settle();
  drags(&mut screen, -300.0);
  screen.settle();
  assert!(!screen.is_there("to-the-end"), "at the end it stays there");
}

#[test]
fn edge_of_the_pane_shows_a_quiet_line() {
  let stage = Stage::with(scene::world_with(scene::csv_server_runs()));
  let mut screen = opened(&stage);
  let line = |screen: &mut Screen<'_>| {
    let (edge, page) = (screen.bounds(EDGE), screen.bounds("page"));
    let painted = screen.painted();
    let line = painted.into_iter().find(|quad| {
      let is_colored = matches!(quad.content, QuadContent::Rect { color, .. } if color.a() > 0);
      is_colored && quad.width == 2.0 && quad.x == edge.x + 3.0
    });
    line.map(|line| (line.y - page.y, page.y + page.height - line.y - line.height))
  };
  assert_eq!(line(&mut screen), None);
  screen.hover(EDGE);
  screen.settle();
  assert_eq!(screen.cursor(), CursorIcon::EwResize);
  assert_eq!(line(&mut screen), Some((16.0, 16.0)));
  screen.leave();
  screen.settle();
  assert_eq!(line(&mut screen), None);
  let (x, y) = screen.bounds(EDGE).center();
  screen.hold_down(EDGE);
  screen.hover_at(x - 244.0, y);
  screen.settle();
  assert_eq!(line(&mut screen), Some((16.0, 16.0)));
  screen.picture("side-pane-being-widened");
  screen.let_go_at(x - 244.0, y);
}

#[test]
fn edge_of_the_pane_leaves_the_focus_to_the_message_box() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  screen.click("message-text");
  drags(&mut screen, -50.0);
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  let (x, y) = screen.bounds(EDGE).center();
  screen.click_at(x, y, MouseButton::Left, 1);
  assert_eq!(wide(&mut screen), 450.0, "a press alone moves nothing");
}

#[test]
fn details_end_above_the_message_box_beside_the_chat_and_over_it() {
  let stage = Stage::with(scene::world_with(scene::csv_server_runs()));
  for (window, place) in [
    ((SIZE.0, 600), "place-of-details"),
    ((1340, 600), "details-over"),
    ((700, 600), "details-over"),
  ] {
    let mut screen = Screen::on(&stage);
    screen.resize(window.0, window.1);
    screen.open(CSV);
    if window.0 > 1000 {
      screen.desk.side.open(CHANGES);
    }
    screen.settle();
    if place == "details-over" {
      screen.click("title-bar-details");
      screen.settle();
    }
    let ends = lines(&mut screen);
    let ends = ends.y + ends.height;
    assert!(!screen.in_view("servers"), "{window:?}");
    screen.scroll(place, 2000.0);
    screen.settle();
    assert!(screen.in_view("servers"), "{window:?}");
    let last = screen.bounds("servers");
    assert!(last.y + last.height <= ends, "{window:?}: {last:?} below {ends}");
    assert!(screen.is_there(place));
  }
}

fn tops_of_cards_in(screen: &mut Screen<'_>, place: &str) -> Vec<f32> {
  let top = screen.bounds(place).y;
  let cards = ["project-folder", "context", "context-Codex", "servers"];
  cards.map(|card| screen.bounds(card).y - top).to_vec()
}

#[test]
fn details_go_from_beside_the_chat_to_over_it_and_back_as_they_were() {
  const HIGH: u32 = 500;
  let stage = Stage::with(scene::world_with(scene::csv_server_runs()));
  for waits in [true, false] {
    let mut screen = Screen::on(&stage);
    screen.resize(SIZE.0, HIGH);
    screen.open(CSV);
    screen.settle();
    screen.click("context");
    screen.settle();
    let mut stood = Vec::new();
    for down in [0.0, 60.0] {
      screen.scroll("place-of-details", down);
      screen.settle();
      let beside = tops_of_cards_in(&mut screen, "place-of-details");
      screen.resize(700, HIGH);
      if waits {
        screen.settle();
      }
      screen.click("title-bar-details");
      if waits {
        screen.settle();
      }
      let over = tops_of_cards_in(&mut screen, "details-over");
      screen.settle();
      assert_eq!(tops_of_cards_in(&mut screen, "details-over"), over, "{waits}, {down}");
      screen.resize(SIZE.0, HIGH);
      if waits {
        screen.settle();
      }
      assert_eq!(
        tops_of_cards_in(&mut screen, "place-of-details"),
        beside,
        "{waits}, {down}"
      );
      screen.settle();
      assert_eq!(
        tops_of_cards_in(&mut screen, "place-of-details"),
        beside,
        "{waits}, {down}"
      );
      assert!(!screen.is_there("details-over"));
      stood.push([beside[0], over[0]]);
    }
    let [[beside, over], [beside_scrolled, over_scrolled]] = stood[..] else {
      panic!("it was scrolled once")
    };
    assert_eq!((beside - beside_scrolled, over - over_scrolled), (60.0, 60.0));
  }
}

#[test]
fn details_go_and_come_with_the_room_unless_one_has_closed_them() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  assert_eq!(is_there(&mut screen), [true, true]);
  screen.desk.side.widen(500.0, false);
  for (window, has_details, pane) in [
    (1440, true, 416.0),
    (1344, true, 320.0),
    (1343, false, 500.0),
    (1440, true, 416.0),
    (SIZE.0, true, 500.0),
  ] {
    screen.resize(window, SIZE.1);
    assert_eq!(is_there(&mut screen), [true, has_details], "{window}");
    assert_eq!(wide(&mut screen), pane, "{window}");
    assert!(!screen.is_there("details-over"));
  }
  screen.click("title-bar-details");
  assert_eq!(is_there(&mut screen), [true, false]);
  for window in [1440, SIZE.0] {
    screen.resize(window, SIZE.1);
    assert_eq!(is_there(&mut screen), [true, false], "{window}: one has closed them");
    assert_eq!(wide(&mut screen), 500.0, "{window}: nobody needs the room");
  }
}

#[test]
fn details_give_way_to_a_pane_that_is_dragged_over_them_until_both_have_room() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  drags(&mut screen, -140.0);
  for (window, has_details, pane) in [
    (SIZE.0, false, 540.0),
    (1500, false, 540.0),
    (1564, true, 540.0),
    (1500, true, 476.0),
  ] {
    screen.resize(window, SIZE.1);
    assert_eq!(is_there(&mut screen), [true, has_details], "{window}");
    assert_eq!(wide(&mut screen), pane, "{window}");
  }
}

#[test]
fn edge_of_the_pane_leaves_the_arrows_to_the_message_box() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  screen.click("message-text");
  screen.write("ferr");
  for key in ["Left", "Left", "Right"] {
    screen.key(key);
  }
  screen.write("-");
  assert_eq!(screen.value("message-text"), "fer-r");
  assert_eq!(wide(&mut screen), 400.0);
}

#[test]
fn edge_of_a_pane_over_the_chat_leaves_a_question_in_sight() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.resize(760, 760);
  screen.open(CSV);
  screen.click("message-text");
  screen.desk.side.open(CHANGES);
  screen.settle();
  let pane = screen.bounds("place-of-panes");
  assert!(pane.y + pane.height > screen.bounds("message").y);
  let question = wants_to_run(&stage);
  screen.settle();
  let (pane, card) = (screen.bounds("place-of-panes"), screen.bounds("approval"));
  assert!(pane.y + pane.height <= card.y, "{pane:?} {card:?}");
  screen.wait(Duration::from_millis(600));
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  screen.key("Ctrl+Enter");
  let answered = stage.asked(|ask| match ask {
    Ask::Answer { question, .. } => Some(*question),
    _ => None,
  });
  assert_eq!(answered, [question]);
}
