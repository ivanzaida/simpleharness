use std::sync::Arc;
use std::time::Duration;

use lurq::app::events::MouseButton;
use serde_json::{Value, json};
use simpleharness::known::OpenChat;
use simpleharness_link::approval::{Approval, Need, Offer};
use simpleharness_link::chat::{Question, What};
use simpleharness_link::goal::{Check, Goal, State};
use simpleharness_link::messages::{Ask, Refusal};
use simpleharness_link::question::ProposedPlan;
use simpleharness_link::told;
use simpleharness_link::turn::{FailureKind, ToolCall};
use simpleharness_ui::motion::{FOLDS, GOES, LONGEST, OPENS};
use simpleharness_ui::screen::STEERS;

use crate::support::conversation::{Conversation, who};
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

fn chat_at_work() -> Conversation {
  let mut chat = scene::csv(Far::Passed);
  chat.said("Look at the blank lines as well.");
  chat.begins(&scene::codex());
  chat.text("I look.");
  chat.ends_at(scene::now());
  chat
}

fn at_work() -> Stage {
  let mut world = scene::world_with(chat_at_work());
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

#[track_caller]
fn is_in_the_middle(screen: &mut Screen<'_>) {
  let (own, page) = (screen.bounds("message"), screen.bounds("lines-in-sight"));
  assert_eq!(own.x - page.x, page.x + page.width - own.x - own.width);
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
fn around_the_box_the_focus_goes_on_from_a_card_as_soon_as_it_is_answered() {
  for (card, question, no) in cards() {
    let stage = at_work();
    let mut screen = opened(&stage);
    asks(&mut screen, question);
    screen.wait(SECOND);
    let news = stage.holds_news();
    screen.click(no);
    screen.settle();
    assert!(!shown(&screen).asked.get_untracked().is_empty(), "{card}");
    assert_eq!(screen.focus().as_deref(), Some(TEXT), "{card}");
    screen.write("Also the night bus");
    drop(news);
    screen.until("the runner has told it", |screen| {
      shown(screen).asked.get_untracked().is_empty()
    });
    screen.settle();
    assert!(screen.is_there(card), "{card}");
    assert_eq!(screen.focus().as_deref(), Some(TEXT), "{card}");
    screen.click("message-attach");
    let before = screen.desk.places.message_box().get_untracked();
    screen.wait(SECOND);
    assert!(!screen.is_there(card), "{card}");
    assert_eq!(screen.value(TEXT), "Also the night bus", "{card}");
    assert_eq!(screen.desk.places.message_box().get_untracked(), before, "{card}");
  }
}

#[test]
fn around_the_box_the_key_that_answers_writes_nothing_and_sends_nothing() {
  for key in ["Enter", "Space"] {
    let stage = at_work();
    let mut screen = opened(&stage);
    shown(&screen).draft.text.set("Also the night bus".to_owned());
    asks(&mut screen, command("cargo test"));
    screen.wait(SECOND);
    screen.click(TEXT);
    while screen.focus().as_deref() != Some("approval-deny") {
      screen.key("Shift+Tab");
    }
    screen.hold(key, 3);
    screen.settle();
    assert_eq!(answers(&stage), 1, "{key}");
    assert_eq!(screen.value(TEXT), "Also the night bus", "{key}");
  }
}

#[test]
fn around_the_box_a_card_that_only_stays_takes_no_press() {
  let mail = Question::Approval(Approval {
    call: ToolCall {
      id: "s1".to_owned(),
      tool: "send_message".to_owned(),
      arguments: Value::Null,
    },
    needs: vec![Need::Message {
      to: HEIC,
      title: "Photos".to_owned(),
      text: ["Is the feed done?"; 30].join("\n"),
      may_do_more: None,
    }],
    changes: Vec::new(),
    offers: Vec::new(),
  });
  let long = command(&["cargo test"; 30].join("\n"));
  for (question, link) in [(mail, "approval-link-0"), (long, "approval-more-0")] {
    let mut world = scene::world_with(chat_at_work());
    // The name of a chat that is not there is no link.
    world.chats.retain(|chat| [CSV, HEIC].contains(&chat.listed.id));
    let stage = Stage::with(world);
    let mut screen = opened(&stage);
    asks(&mut screen, question);
    screen.wait(SECOND);
    screen.click("approval-deny");
    screen.settle();
    assert_eq!(answers(&stage), 1, "{link}");
    let (high, place) = (above_the_box(&mut screen), screen.desk.places.now().get_untracked());
    let says = screen.text("approval");
    let parts = screen.ids("approval-");
    assert!(parts.iter().any(|id| id == link), "{link} is not in {parts:?}");
    for part in &parts {
      let (x, y) = screen.bounds(part).center();
      screen.click_at(x, y, MouseButton::Left, 1);
      screen.settle();
      assert_eq!(screen.desk.places.now().get_untracked(), place, "{part}");
      assert!(screen.is_there("approval"), "{part}");
      assert!(!screen.is_there("close-proposed"), "{part}");
      assert_eq!(screen.text("approval"), says, "{part}");
      assert_eq!(above_the_box(&mut screen), high, "{part}");
    }
    assert_eq!(answers(&stage), 1, "{link}");
  }
}

#[test]
fn around_the_box_the_line_at_work_waits_also_when_a_message_is_queued() {
  let stage = at_work();
  let mut screen = opened(&stage);
  stage.chat(CSV, |chat| {
    chat.calls("r1", "run_command", json!({ "command": "cargo fmt" }));
    chat.gives("r1", "Done.");
    let steps = json!({ "plan": [{ "step": "Read the files", "status": "in_progress" }] });
    chat.uses("p1", "update_plan", steps, "Done.");
    chat.calls("a1", "run_command", json!({ "command": "cargo test" }));
  });
  asks(&mut screen, command("cargo test"));
  screen.wait(SECOND);
  assert!(screen.text("lines").contains("cargo fmt"));
  screen.click("approval-deny");
  screen.settle();
  screen.write("Also the night bus");
  screen.awaits(STEERS);
  screen.key("Ctrl+Enter");
  screen.until("it waits", |screen| !shown(screen).waiting.get_untracked().is_empty());
  screen.settle();
  assert!(screen.is_there("approval") && !screen.is_there("at-work"));
  stage.chat(CSV, |chat| chat.takes_what_is_for_it());
  screen.until("the agent has it", |screen| {
    shown(screen).waiting.get_untracked().is_empty()
  });
  screen.settle();
  assert!(screen.is_there("approval") && !screen.is_there("at-work"));
  assert!(screen.shows("Also the night bus"), "it is among the lines at once");
  let stands_at = |screen: &mut Screen<'_>, words: &str| {
    let lines = screen.text("lines");
    lines
      .find(words)
      .unwrap_or_else(|| panic!("`{words}` is not in {lines}"))
  };
  let is_above_the_plan = |screen: &mut Screen<'_>| {
    let said = stands_at(screen, "Also the night bus");
    assert!(said < stands_at(screen, "Read the files"));
    said
  };
  let said = is_above_the_plan(&mut screen);
  assert!(
    screen.text("lines")[..said].contains("cargo fmt"),
    "its steps are not in the line at work yet"
  );
  screen.wait(STAYS);
  screen.after(Duration::ZERO);
  assert!(screen.is_there("at-work"));
  is_above_the_plan(&mut screen);
}

#[test]
fn around_the_box_nothing_moves_for_who_has_scrolled_up() {
  let mut chat = scene::csv(Far::Passed);
  for turn in 0..20 {
    chat.said(&format!("Question {turn}"));
    chat.begins(&scene::codex());
    chat.text("It is said in one line.");
    chat.ends_at(scene::now());
  }
  let mut world = scene::world_with(chat);
  world.chats.truncate(1);
  let stage = Stage::with(world);
  let mut screen = opened(&stage);
  screen.scroll("lines", -400.0);
  screen.awaits_id("lines-end");
  screen.settle();
  let question = asks(&mut screen, command("cargo test"));
  let high = above_the_box(&mut screen);
  assert_eq!(high, screen.bounds("approval").height + 8.0);
  screen.after(OPENS);
  assert_eq!(above_the_box(&mut screen), high);
  withdraws(&mut screen, question);
  assert_eq!(above_the_box(&mut screen), 0.0);
  let chat = shown(&screen);
  chat.refused.set(Some(refusal().into()));
  screen.turn();
  screen.after(Duration::ZERO);
  let high = above_the_box(&mut screen);
  assert!(high > 8.0);
  screen.after(OPENS);
  assert_eq!(above_the_box(&mut screen), high);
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

#[test]
fn around_the_box_the_line_of_the_changes_goes_on_as_the_sidebar_comes_or_goes() {
  let stage = quiet_world(Far::Passed);
  let mut screen = Screen::on(&stage);
  screen.resize(1100, 900);
  screen.open(CSV);
  screen.desk.side.details().set(false);
  screen.settle();
  screen.hold_still();
  let files = shown(&screen).files.clone();
  let changed = files.get_untracked();
  let whole = above_the_box(&mut screen);
  assert!(screen.is_there("changes-line") && whole > 0.0);
  for (now, lasts, to) in [(Default::default(), FOLDS, 0.0), (changed, OPENS, whole)] {
    let from = whole - to;
    files.set(now);
    screen.turn();
    screen.after(Duration::ZERO);
    screen.after(lasts / 4);
    let (before, wide) = (above_the_box(&mut screen), screen.bounds("lines-in-sight").width);
    is_between(before, from, to);
    screen.click("title-bar-sidebar");
    screen.after(Duration::ZERO);
    assert_ne!(screen.bounds("lines-in-sight").width, wide);
    assert_eq!(above_the_box(&mut screen), before, "it stays where it is");
    screen.after(lasts / 8);
    let then = above_the_box(&mut screen);
    is_between(then, before, to);
    screen.after(lasts - lasts / 4 - lasts / 8);
    assert_eq!(above_the_box(&mut screen), to, "it takes no longer");
    screen.rest();
    assert_eq!(above_the_box(&mut screen), to);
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
  is_in_the_middle(&mut screen);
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

  let own = shown(&screen).number.get_untracked().unwrap();
  screen.open(HEIC);
  screen.open(own);
  screen.settle();
  let again = screen.bounds("message");
  assert_eq!((again.x, again.width), (box_after.x, box_after.width));
}

#[test]
fn around_the_box_another_chat_is_there_at_once_while_it_glides() {
  let stage = Stage::drawn();
  let mut screen = writes_a_new_chat(&stage, "Read the timetable");
  let from = lowest(&mut screen);
  begins(&mut screen);
  let own = shown(&screen).number.get_untracked().unwrap();
  screen.after(LONGEST / 2);
  assert!(lowest(&mut screen) > from + 1.0, "it is on its way");
  for chat in [HEIC, own] {
    screen.open(chat);
    screen.settle();
    let there = lowest(&mut screen);
    screen.after(LONGEST / 4);
    assert!((lowest(&mut screen) - there).abs() < 1.0, "{chat}");
    screen.after(LONGEST);
    assert!((lowest(&mut screen) - there).abs() < 1.0, "{chat}");
  }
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
  let before = screen.bounds("message");
  screen.reduce_motion();
  begins(&mut screen);
  assert_eq!(screen.bounds("message").width, before.width);
  is_in_the_middle(&mut screen);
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

#[test]
fn around_the_box_a_message_that_is_refused_leaves_it_at_once() {
  let stage = quiet_world(Far::Passed);
  let mut screen = opened(&stage);
  let low = screen.bounds("message").height;
  let long = ["Read the timetable"; 6].join("\n");
  let writes = |screen: &mut Screen<'_>, words: &str| {
    shown(screen).draft.text.set(words.to_owned());
    screen.turn();
    screen.after(Duration::ZERO);
  };
  screen.click(TEXT);
  writes(&mut screen, &long);
  let high = screen.bounds("message").height;
  stage.refuses(|ask| matches!(ask, Ask::Say { .. }), "The disk is full.");
  screen.key("Enter");
  screen.awaits("The disk is full.");
  screen.settle();
  assert_eq!(screen.bounds("message").height, high);
  writes(&mut screen, "");
  assert_eq!(screen.bounds("message").height, low);

  stage.obeys();
  writes(&mut screen, &long);
  screen.key("Enter");
  screen.until("it is taken", |screen| screen.value(TEXT).is_empty());
  screen.after(Duration::ZERO);
  assert!(screen.bounds("message").height > high - 2.0);
  screen.after(OPENS / 2);
  let half = screen.bounds("message").height;
  is_between(half, low, high);
  screen.after(OPENS / 2);
  assert_eq!(screen.bounds("message").height, low);
  writes(&mut screen, &long);
  writes(&mut screen, "");
  assert_eq!(screen.bounds("message").height, low, "once for each message");
}
