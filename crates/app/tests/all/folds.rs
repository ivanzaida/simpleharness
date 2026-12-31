use std::time::Duration;

use lurq::app::events::MouseButton;
use serde_json::json;
use simpleharness_link::turn::{Ended, Step};
use simpleharness_ui::motion::OPENS;

use crate::helpers::helps;
use crate::support::conversation::Conversation;
use crate::support::scene::{self, CSV, FERRY_TIMES, codex};
use crate::support::screen::Screen;
use crate::support::stage::Stage;
use crate::support::usage;

const SECOND: Duration = Duration::from_secs(1);
const FRAME: Duration = Duration::from_millis(16);
const FRAMES: usize = 20;

fn chat_with(turns: usize) -> Conversation {
  let mut chat = Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0);
  (1..=turns).for_each(|turn| answers(&mut chat, turn));
  chat
}

fn answers(chat: &mut Conversation, turn: usize) {
  chat.said(&format!("Question {turn}"));
  chat.begins(&codex());
  chat.text(&format!("Answer {turn}, which is said in one line."));
  chat.ends(Ended::Done);
}

fn with_a_long_plan(chat: &mut Conversation) {
  chat.said("Work through all of it.");
  chat.begins(&codex());
  let steps: Vec<_> = (1..=30)
    .map(|step| {
      let state = match step {
        ..=14 => "completed",
        15 => "in_progress",
        _ => "pending",
      };
      json!({ "step": format!("Step {step}"), "status": state })
    })
    .collect();
  chat.uses("p1", "update_plan", json!({ "plan": steps }), "The user sees the plan.");
}

fn with_a_long_message(chat: &mut Conversation, lines: usize) {
  let lines: Vec<_> = (1..=lines).map(|line| format!("Line {line}")).collect();
  chat.said(&lines.join("\n"));
  chat.begins(&codex());
  chat.text("I have read it.");
  chat.ends(Ended::Done);
}

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.open(CSV);
  screen.settle();
  screen.hold_still();
  screen
}

fn stage_with(chat: Conversation) -> Stage {
  Stage::with(scene::world_with(chat))
}

fn only(screen: &Screen<'_>, end: &str) -> String {
  let ids = screen.ids("").into_iter().filter(|id| id.ends_with(end));
  let ids: Vec<_> = ids
    .filter(|id| id.starts_with("plan-") || id.starts_with("message-"))
    .collect();
  assert_eq!(ids.len(), 1, "{ids:?}");
  ids[0].clone()
}

fn is_at_the_end(screen: &Screen<'_>) -> bool {
  !screen.is_there("lines-end")
}

fn comes_to_the_middle(screen: &mut Screen<'_>, id: &str) {
  for _ in 0..40 {
    let middle = screen.bounds("lines-in-sight");
    let by = screen.bounds(id).y - middle.y - middle.height / 2.0;
    if by.abs() < 40.0 {
      return;
    }
    screen.scroll("lines", by.clamp(-300.0, 300.0));
    screen.rest();
  }
  panic!("{id} does not come to the middle");
}

#[track_caller]
fn stays_while_it_folds(screen: &mut Screen<'_>, button: &str) {
  let before = screen.bounds(button).y;
  screen.click(button);
  for frame in 0..FRAMES {
    screen.after(FRAME);
    let now = screen.bounds(button).y;
    assert!((now - before).abs() < 1.0, "{now} and not {before} in frame {frame}");
  }
  assert!(screen.text(button).contains("Show"), "it is still there");
}

#[test]
fn folds_a_plan_in_a_chat_and_leaves_the_button_under_the_pointer() {
  let mut chat = chat_with(12);
  with_a_long_plan(&mut chat);
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  let button = only(&screen, "-more");
  screen.click(&button);
  screen.rest();
  screen.scroll("lines", -60.0);
  screen.rest();
  assert!(!is_at_the_end(&screen));
  stays_while_it_folds(&mut screen, &button);
}

#[test]
fn folds_a_long_message_in_a_chat_and_leaves_the_button_under_the_pointer() {
  let mut chat = chat_with(12);
  with_a_long_message(&mut chat, 40);
  (20..=32).for_each(|turn| answers(&mut chat, turn));
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  while screen.ids("message-").iter().all(|id| !id.ends_with("-more")) {
    screen.scroll("lines", -300.0);
    screen.rest();
  }
  let button = only(&screen, "-more");
  comes_to_the_middle(&mut screen, &button);
  screen.click(&button);
  screen.rest();
  comes_to_the_middle(&mut screen, &button);
  stays_while_it_folds(&mut screen, &button);
}

#[test]
fn folds_at_the_end_of_a_chat_stay_at_the_end() {
  let mut chat = chat_with(12);
  with_a_long_plan(&mut chat);
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  let button = only(&screen, "-more");
  let before = screen.bounds("at-work").y;
  for label in ["Show less", "Show more"] {
    screen.click(&button);
    for frame in 0..FRAMES {
      screen.after(FRAME);
      let now = screen.bounds("at-work").y;
      assert!((now - before).abs() < 1.0, "{now} and not {before} in frame {frame}");
      assert!(is_at_the_end(&screen));
    }
    assert!(screen.text(&button).contains(label));
    screen.wait(SECOND);
  }
}

#[test]
fn folds_a_message_higher_than_the_view_at_the_end_and_stays_at_the_end() {
  let mut chat = chat_with(12);
  with_a_long_message(&mut chat, 60);
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  let button = only(&screen, "-more");
  let message = button.trim_end_matches("-more").to_owned();
  let folded = screen.bounds(&message).height;
  let before = screen.bounds(&button).y;
  let view = screen.bounds("lines-in-sight").height;
  for is_open in [true, false, true] {
    screen.click(&button);
    for frame in 0..FRAMES {
      screen.after(FRAME);
      let now = screen.bounds(&button).y;
      assert!((now - before).abs() < 1.0, "{now} and not {before} in frame {frame}");
      assert!(is_at_the_end(&screen));
    }
    let high = screen.bounds(&message).height;
    assert!(if is_open { high > folded + view } else { high == folded }, "{high}");
    screen.wait(SECOND);
  }
}

#[test]
fn folds_a_card_that_comes_beside_a_chat() {
  let mut chat = chat_with(1);
  chat.begins(&codex());
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  assert!(!screen.is_there("context"));
  let below = screen.bounds("servers").y;
  stage.chat(CSV, |chat| chat.step(Step::Context(93_000)));
  screen.awaits_id("context");
  screen.after(OPENS / 2);
  let half = screen.bounds("servers").y;
  screen.after(SECOND);
  let there = screen.bounds("servers").y;
  assert!(below < half && half < there, "{below}, {half}, {there}");
}

#[test]
fn folds_hold_the_button_of_a_card_where_the_pane_is_scrolled_to_its_end() {
  for scale in [1.0, 1.5] {
    let mut chat = chat_with(1);
    chat.begins(&codex());
    for number in 1..=10 {
      helps(&mut chat, number, "tests", None);
    }
    let mut world = usage::all_told();
    world.chats = scene::world_with(chat).chats;
    let stage = Stage::with(world);
    let mut screen = Screen::on(&stage);
    screen.resize(1536, 640);
    screen.open(CSV);
    screen.settle();
    screen.awaits_id("usage");
    screen.click("usage");
    screen.settle();
    for _ in 0..20 {
      screen.turn_wheel("helpers", 100.0);
    }
    screen.settle();
    screen.scale(scale);
    screen.resize((1536.0 * scale) as u32, (640.0 * scale) as u32);
    screen.settle();
    screen.hold_still();
    let before = screen.bounds("more-helpers").y;
    for many in [10, 3, 10] {
      let (x, y) = screen.bounds("more-helpers").center();
      screen.click_at(x * scale, y * scale, MouseButton::Left, 1);
      for frame in 0..FRAMES {
        screen.after(FRAME);
        let now = screen.bounds("more-helpers").y;
        assert!(
          (now - before).abs() < 1.0,
          "{now} and not {before} in frame {frame} at {scale}"
        );
      }
      assert_eq!(screen.ids("helper-").len(), many);
      screen.wait(SECOND);
    }
  }
}

#[test]
fn folds_open_a_long_message_away_from_the_end_and_leave_its_text_where_it_is() {
  for (lines, up) in [(60, -140.0), (60, -40.0), (300, -140.0)] {
    let mut chat = chat_with(12);
    with_a_long_message(&mut chat, lines);
    let stage = stage_with(chat);
    let mut screen = opened(&stage);
    let button = only(&screen, "-more");
    let message = button.trim_end_matches("-more").to_owned();
    screen.scroll("lines", up);
    screen.rest();
    assert!(!is_at_the_end(&screen));
    let (sight, at) = (screen.bounds("lines-in-sight"), screen.bounds(&button));
    assert!(at.y + at.height < sight.y + sight.height, "it can be pressed");
    let before = screen.bounds(&message).y;
    screen.click(&button);
    for frame in 0..FRAMES {
      screen.after(FRAME);
      let now = screen.bounds(&message).y;
      assert!(
        (now - before).abs() < 1.0,
        "{now} and not {before} in frame {frame}, {lines} lines"
      );
    }
  }
}

#[test]
fn folds_open_an_output_in_a_step_that_was_just_opened_and_leave_its_text_where_it_is() {
  let mut chat = chat_with(12);
  chat.said("Look for it.");
  chat.begins(&codex());
  let lines: Vec<_> = (1..=60).map(|line| format!("line {line}")).collect();
  chat.uses("look", "search", json!({ "pattern": "row" }), &lines.join("\n"));
  chat.ends(Ended::Done);
  (20..=32).for_each(|turn| answers(&mut chat, turn));
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  while screen.ids("step-").is_empty() {
    screen.scroll("lines", -300.0);
    screen.rest();
  }
  let step = screen.ids("step-")[0].clone();
  comes_to_the_middle(&mut screen, &step);
  screen.click(&step);
  screen.rest();
  screen.after(SECOND);
  let more = screen.ids("").into_iter().find(|id| id.ends_with("-back-more"));
  let more = more.expect("what it gave back is cut");
  let (sight, at) = (screen.bounds("lines-in-sight"), screen.bounds(&more));
  assert!(at.y + at.height < sight.y + sight.height, "it can be pressed");
  let before = screen.bounds(&step).y;
  screen.click(&more);
  for frame in 0..FRAMES {
    screen.after(FRAME);
    let now = screen.bounds(&step).y;
    assert!((now - before).abs() < 1.0, "{now} and not {before} in frame {frame}");
  }
  assert!(!screen.in_view(&more), "it went down with its text");
}
