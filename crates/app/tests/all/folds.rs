use std::time::Duration;

use serde_json::json;
use simpleharness_link::turn::{Ended, Step};
use simpleharness_ui::motion::OPENS;

use crate::support::conversation::Conversation;
use crate::support::scene::{self, CSV, FERRY_TIMES, codex};
use crate::support::screen::Screen;
use crate::support::stage::Stage;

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
  for _ in ["more", "less"] {
    screen.click(&button);
    for frame in 0..FRAMES {
      screen.after(FRAME);
      let now = screen.bounds("at-work").y;
      assert!((now - before).abs() < 1.0, "{now} and not {before} in frame {frame}");
      assert!(is_at_the_end(&screen));
    }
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
  for _ in ["more", "less", "more"] {
    screen.click(&button);
    for frame in 0..FRAMES {
      screen.after(FRAME);
      let now = screen.bounds(&button).y;
      assert!((now - before).abs() < 1.0, "{now} and not {before} in frame {frame}");
      assert!(is_at_the_end(&screen));
    }
  }
  assert!(screen.bounds(&message).height > folded + screen.bounds("lines-in-sight").height);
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
