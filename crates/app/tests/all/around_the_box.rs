use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use simpleharness::known::OpenChat;
use simpleharness_link::approval::{Approval, Need, Offer};
use simpleharness_link::chat::{Question, What};
use simpleharness_link::goal::{Check, Goal, State};
use simpleharness_link::messages::{Ask, Refusal};
use simpleharness_link::question::ProposedPlan;
use simpleharness_link::told;
use simpleharness_link::turn::{FailureKind, ToolCall};
use simpleharness_ui::motion::{FOLDS, GOES, LONGEST, OPENS};

use crate::support::conversation::who;
use crate::support::scene::{self, CSV, FERRY_TIMES, Far, HEIC};
use crate::support::screen::Screen;
use crate::support::stage::Stage;

const SECOND: Duration = Duration::from_secs(1);
const STAYS: Duration = Duration::from_millis(400);
const TEXT: &str = "message-text";

fn quiet_world(until: Far) -> Stage {
  let mut world = scene::world_with(scene::csv(until));
  // In others an agent works, and its ring turns.
  world.chats.truncate(1);
  Stage::with(world)
}

fn at_work() -> Stage {
  let mut chat = scene::csv(Far::Passed);
  chat.said("Look at the blank lines as well.");
  chat.begins(&scene::codex());
  chat.text("I look.");
  chat.ends_at(scene::now());
  let mut world = scene::world_with(chat);
  world.chats.truncate(1);
  Stage::with(world)
}

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.open(CSV);
  screen.settle();
  screen.hold_still();
  screen
}

fn shown(screen: &Screen<'_>) -> OpenChat {
  screen.desk.known.shown().get_untracked()
}

fn command(command: &str) -> Question {
  Question::Approval(Approval {
    call: ToolCall {
      id: "a1".to_owned(),
      tool: "run_command".to_owned(),
      arguments: Value::Null,
    },
    needs: vec![Need::Command {
      command: command.to_owned(),
      shell: "PowerShell".to_owned(),
      folder: FERRY_TIMES.to_owned(),
      is_own_folder: true,
      background: false,
      secrets: Vec::new(),
    }],
    changes: Vec::new(),
    offers: vec![Offer::Command(command.to_owned())],
  })
}

fn asks(screen: &mut Screen<'_>, question: Question) -> u64 {
  let number = screen.stage.chat(CSV, |chat| chat.asks(who("Codex"), question));
  screen.settle();
  screen.after(Duration::ZERO);
  number
}

fn withdraws(screen: &mut Screen<'_>, question: u64) {
  screen.stage.chat(CSV, |chat| chat.add(What::Withdrawn { question }));
  screen.settle();
  screen.after(Duration::ZERO);
}

fn above_the_box(screen: &mut Screen<'_>) -> f32 {
  let lines = screen.bounds("lines-in-sight");
  screen.bounds("message").y - lines.y - lines.height
}

#[track_caller]
fn is_between(now: f32, one: f32, other: f32) {
  let (least, most) = (one.min(other), one.max(other));
  assert!(now > least + 1.0 && now < most - 1.0, "{now}, from {one} to {other}");
}

fn cards() -> [(&'static str, Question, &'static str); 3] {
  [
    ("approval", command("cargo test"), "approval-deny"),
    (
      "question",
      Question::Choices(vec![crate::questions::where_to()]),
      "question-close",
    ),
    (
      "proposed-plan",
      Question::Plan(ProposedPlan {
        title: "Skip blank lines".into(),
        plan: "Move the reader first.".into(),
      }),
      "proposed-plan-close",
    ),
  ]
}

fn answers(stage: &Stage) -> usize {
  stage.asked(|ask| matches!(ask, Ask::Answer { .. }).then_some(())).len()
}

#[test]
fn around_the_box_a_card_that_is_answered_waits_for_the_next_in_its_place() {
  for (card, question, no) in cards() {
    let stage = at_work();
    let mut screen = opened(&stage);
    asks(&mut screen, question.clone());
    screen.wait(SECOND);
    let (stood, high) = (screen.bounds(card), above_the_box(&mut screen));
    assert!(!screen.is_there("at-work"), "{card}");
    screen.click(no);
    screen.settle();
    assert_eq!(answers(&stage), 1, "{card}: it counts at once");
    assert!(shown(&screen).asked.get_untracked().is_empty(), "{card}");
    screen.wait(STAYS / 2);
    assert_eq!(screen.bounds(card), stood, "{card}");
    assert!(!screen.is_there("at-work"), "{card}");

    asks(&mut screen, question);
    assert_eq!(
      (screen.bounds(card), above_the_box(&mut screen)),
      (stood, high),
      "{card}"
    );
    screen.wait(SECOND);
    assert_eq!(
      (screen.bounds(card), above_the_box(&mut screen)),
      (stood, high),
      "{card}"
    );
    screen.click(no);
    screen.settle();
    assert_eq!(answers(&stage), 2, "{card}");
    screen.click(no);
    screen.wait(STAYS - Duration::from_millis(20));
    assert!(screen.is_there(card) && !screen.is_there("at-work"), "{card}");
    screen.wait(Duration::from_millis(20));
    screen.after(Duration::ZERO);
    assert!(!screen.is_there(card) && screen.is_there("at-work"), "{card}");
    screen.wait(FOLDS);
    assert_eq!(above_the_box(&mut screen), 0.0, "{card}");
    assert_eq!(answers(&stage), 2, "{card}: nothing is pressed twice");
  }
}

#[test]
fn around_the_box_the_focus_goes_on_from_a_card_as_soon_as_its_question_is_gone() {
  for (card, question, no) in cards() {
    let stage = at_work();
    let mut screen = opened(&stage);
    asks(&mut screen, question);
    screen.wait(SECOND);
    screen.click(no);
    screen.settle();
    assert!(screen.is_there(card), "{card}");
    assert_eq!(screen.focus().as_deref(), Some(TEXT), "{card}");
    screen.write("Also the night bus");
    screen.click("message-attach");
    let before = screen.desk.places.message_box().get_untracked();
    screen.wait(SECOND);
    assert!(!screen.is_there(card), "{card}");
    assert_eq!(screen.value(TEXT), "Also the night bus", "{card}");
    assert_eq!(screen.desk.places.message_box().get_untracked(), before, "{card}");
  }
}

#[test]
fn around_the_box_a_card_stays_no_longer_with_less_motion_and_no_shorter() {
  let stage = at_work();
  let mut screen = opened(&stage);
  screen.reduce_motion();
  asks(&mut screen, command("cargo test"));
  let high = above_the_box(&mut screen);
  assert_eq!(high, screen.bounds("approval").height + 8.0, "it is there at once");
  screen.wait(SECOND);
  screen.click("approval-deny");
  screen.settle();
  screen.wait(STAYS / 2);
  assert_eq!(above_the_box(&mut screen), high);
  screen.stage.backstage.wait(STAYS / 2);
  screen.settle();
  assert_eq!(above_the_box(&mut screen), 0.0, "it is gone at once");
}

#[test]
fn around_the_box_a_card_comes_and_goes_and_turns_round_on_its_way() {
  let stage = quiet_world(Far::Passed);
  let mut screen = opened(&stage);
  let begins = above_the_box(&mut screen);
  assert_eq!(begins, 0.0);
  let question = asks(&mut screen, command("cargo test"));
  assert!(above_the_box(&mut screen) <= 1.0, "it only begins");
  screen.after(OPENS / 2);
  let half = above_the_box(&mut screen);
  screen.after(OPENS / 2);
  let whole = above_the_box(&mut screen);
  assert_eq!(whole, screen.bounds("approval").height + 8.0);
  is_between(half, 0.0, whole);
  screen.wait(SECOND);

  withdraws(&mut screen, question);
  assert_eq!(above_the_box(&mut screen), whole);
  screen.after(FOLDS / 2);
  let half = above_the_box(&mut screen);
  is_between(half, 0.0, whole);
  screen.key("Ctrl+Enter");
  assert_eq!(answers(&stage), 0, "it takes no press any more");
  asks(&mut screen, command("cargo fmt"));
  assert!(
    (above_the_box(&mut screen) - half).abs() < 0.01,
    "it turns round where it is"
  );
  screen.after(OPENS);
  assert_eq!(above_the_box(&mut screen), whole);
}

#[test]
fn around_the_box_a_card_that_gets_longer_goes_to_its_new_height() {
  let stage = quiet_world(Far::Passed);
  let mut screen = opened(&stage);
  let long = (0..12)
    .map(|line| format!("echo {line}"))
    .collect::<Vec<_>>()
    .join("\n");
  asks(&mut screen, command(&long));
  screen.wait(SECOND);
  let before = above_the_box(&mut screen);
  let more = screen.ids("approval-").into_iter().find(|id| id.contains("more"));
  screen.click(&more.expect("not all lines are shown"));
  screen.after(Duration::ZERO);
  assert_eq!(above_the_box(&mut screen), before);
  screen.after(OPENS / 2);
  let half = above_the_box(&mut screen);
  screen.after(OPENS / 2);
  let after = above_the_box(&mut screen);
  is_between(half, before, after);
  assert_eq!(after, screen.bounds("approval").height + 8.0);
}

#[test]
fn around_the_box_what_the_chat_has_as_it_is_opened_is_there_at_once() {
  let stage = quiet_world(Far::Passed);
  stage.chat(CSV, |chat| _ = chat.asks(who("Codex"), command("cargo test")));
  let mut screen = Screen::on(&stage);
  screen.settle();
  screen.hold_still();
  screen.open(CSV);
  screen.settle();
  let high = above_the_box(&mut screen);
  assert!(high > 0.0);
  assert_eq!(high, screen.bounds("approval").height + 8.0);
  screen.after(OPENS);
  assert_eq!(above_the_box(&mut screen), high);
}

fn refusal() -> Refusal {
  Refusal {
    kind: FailureKind::Other,
    told: told!("later.gone"),
  }
}

#[test]
fn around_the_box_a_goal_and_a_refusal_come_and_go_and_then_nothing_is_drawn() {
  type Turns = fn(&OpenChat, bool);
  let goal: Turns = |chat, is_there| {
    let goal = Goal {
      condition: "All tests pass".to_owned(),
      state: State::Paused,
      worked: 0,
      since: None,
      check: Check::default(),
      last: None,
    };
    chat.goal.set(is_there.then(|| Arc::new(goal)));
  };
  let refused: Turns = |chat, is_there| chat.refused.set(is_there.then(|| refusal().into()));
  for (what, turns) in [("goal", goal), ("refused-close", refused)] {
    let stage = quiet_world(Far::Passed);
    let mut screen = opened(&stage);
    let chat = shown(&screen);
    let mut whole = 0.0;
    for (is_there, lasts) in [(true, OPENS), (false, FOLDS)] {
      let from = above_the_box(&mut screen);
      turns(&chat, is_there);
      screen.turn();
      screen.after(Duration::ZERO);
      assert!((above_the_box(&mut screen) - from).abs() <= 1.0, "{what}");
      screen.after(lasts / 2);
      let half = above_the_box(&mut screen);
      screen.after(lasts / 2);
      let to = above_the_box(&mut screen);
      is_between(half, from, to);
      assert_eq!(screen.is_there(what), is_there);
      whole = f32::max(whole, to);
      screen.draws_in(SECOND);
      assert_eq!(screen.draws_in(SECOND), 0, "{what}");
    }
    assert_eq!(above_the_box(&mut screen), 0.0, "{what}");
    screen.reduce_motion();
    turns(&chat, true);
    screen.turn();
    screen.after(Duration::ZERO);
    assert_eq!(above_the_box(&mut screen), whole, "{what}: at once with less motion");
    turns(&chat, false);
    screen.turn();
    screen.after(Duration::ZERO);
    assert_eq!(above_the_box(&mut screen), 0.0, "{what}");
  }
}

/// Where it is seen and not where it is laid out: of the row below the box, the lowest of the page.
fn lowest(screen: &mut Screen<'_>) -> f32 {
  let page = screen.bounds("page");
  let letters = screen.drawn().glyphs;
  let own = letters
    .iter()
    .filter(|glyph| (page.x..page.x + page.width).contains(&glyph.x));
  own.map(|glyph| glyph.y + glyph.height).fold(0.0, f32::max)
}

fn writes_a_new_chat<'s>(stage: &'s Stage, words: &str) -> Screen<'s> {
  let mut screen = Screen::on(stage);
  screen.awaits_id(TEXT);
  screen.settle();
  screen.hold_still();
  screen.click(TEXT);
  shown(&screen).draft.text.set(words.to_owned());
  screen.settle();
  screen.after(SECOND);
  screen
}

fn begins(screen: &mut Screen<'_>) {
  screen.key("Enter");
  let known = screen.desk.known.clone();
  screen.until("the chat has begun", |_| {
    known.shown().get_untracked().number.get_untracked().is_some()
  });
  screen.settle();
}

#[test]
fn around_the_box_the_first_message_lets_it_glide_down() {
  let stage = Stage::drawn();
  let mut screen = writes_a_new_chat(&stage, "Read the timetable");
  let (box_before, from) = (screen.bounds("message"), lowest(&mut screen));
  assert_eq!(box_before.width, 760.0);
  let held = stage.holds(|ask| matches!(ask, Ask::Say { .. }));
  begins(&mut screen);
  assert!(!screen.is_there("message-send"));
  let box_after = screen.bounds("message");
  assert_eq!(box_after.width, box_before.width);
  let way = box_after.y - box_before.y;
  assert!(way > 100.0, "{way}");
  let begins = lowest(&mut screen);
  assert!((begins - from).abs() < 1.0, "{begins} and not {from}");
  assert!(screen.shows("What should we work on in ferry-times?"), "it fades");
  screen.after(GOES);
  screen.after(Duration::ZERO);
  assert!(!screen.shows("What should we work on in ferry-times?"));
  screen.after(LONGEST / 2 - GOES);
  let half = lowest(&mut screen);
  screen.after(LONGEST / 2);
  let to = lowest(&mut screen);
  is_between(half, from, to);
  assert!((to - from - way).abs() < 1.0, "{to} of {from} and {way}");
  held.go();
  screen.settle();
  screen.rest();
  assert!((lowest(&mut screen) - to).abs() < 1.0);

  screen.open(HEIC);
  screen.settle();
  let there = lowest(&mut screen);
  screen.after(LONGEST);
  assert_eq!(lowest(&mut screen), there, "another chat is there at once");
}

#[test]
fn around_the_box_the_first_message_comes_as_its_box_makes_way() {
  let stage = Stage::drawn();
  let mut screen = writes_a_new_chat(&stage, "Read the timetable");
  let held = stage.holds(|ask| matches!(ask, Ask::Say { .. }));
  assert!(
    !screen.is_there("at-work"),
    "nothing stands above the box in the middle"
  );
  begins(&mut screen);
  screen.after(Duration::from_millis(80));
  assert!(screen.is_there("at-work"));
  assert_eq!(screen.seen("at-work"), 0.0);
  screen.after(OPENS / 2);
  let half = screen.seen("at-work");
  assert!(half > 0.05 && half < 0.95, "{half}");
  screen.after(OPENS / 2);
  let whole = screen.seen("at-work");
  assert!(whole > half && whole > 0.9, "{whole}");
  held.go();
}

#[test]
fn around_the_box_nothing_glides_with_less_motion() {
  let stage = Stage::drawn();
  let mut screen = writes_a_new_chat(&stage, "Read the timetable");
  screen.reduce_motion();
  begins(&mut screen);
  let there = lowest(&mut screen);
  assert!(!screen.shows("What should we work on in ferry-times?"));
  assert!(screen.seen("at-work") > 0.9);
  screen.after(LONGEST);
  assert!((lowest(&mut screen) - there).abs() < 1.0);
}

#[test]
fn around_the_box_a_long_first_message_leaves_it_by_and_by() {
  let stage = Stage::drawn();
  let mut screen = writes_a_new_chat(&stage, &["Read the timetable"; 6].join("\n"));
  let high = screen.bounds("message").height;
  begins(&mut screen);
  screen.until("it is taken", |screen| screen.value(TEXT).is_empty());
  screen.after(Duration::ZERO);
  let now = screen.bounds("message").height;
  assert!((now - high).abs() < 2.0, "{now} and not {high}");
  screen.after(LONGEST);
  let low = screen.bounds("message").height;
  assert!(low < high / 2.0, "{low} of {high}");
}
