use serde_json::json;
use simpleharness::known::OpenChat;
use simpleharness_link::chat::{Message, What};
use simpleharness_link::commands::Command;
use simpleharness_link::goal::{By, Check, Checked, Goal, OfGoal, Run, State, Why};
use simpleharness_link::messages::Ask;
use simpleharness_link::turn::Ended;
use simpleharness_ui::presses::DOUBLE;

use crate::support::conversation::Conversation;
use crate::support::scene::{CLAUDE, CSV, FERRY_TIMES, Far, claude, csv, now, world_with};
use crate::support::screen::Screen;
use crate::support::stage::{Reach, Stage};

const TEXT: &str = "message-text";
const GOAL: &str = "/goal All tests pass";
const PRINTED: &str =
  "running 9 tests\n\ntest result: FAILED. 6 passed; 3 failed; 0 ignored; 0 measured; 0 filtered out";
const MINUTE: u64 = 60_000;

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.open(CSV);
  screen.click(TEXT);
  screen.settle();
  screen
}

fn shown(screen: &Screen<'_>) -> OpenChat {
  screen.desk.known.shown().get_untracked()
}

fn types(screen: &mut Screen<'_>, text: &str) {
  screen.key("Ctrl+A");
  screen.key("Backspace");
  screen.write(text);
  screen.settle();
}

fn presses(screen: &mut Screen<'_>, id: &str) {
  screen.settle();
  screen.wait(DOUBLE);
  screen.click(id);
  screen.settle();
}

fn line(screen: &Screen<'_>) -> String {
  let is_symbol = |char| ('\u{e000}'..='\u{f8ff}').contains(&char);
  let says = screen.text("goal").replace(is_symbol, " ");
  says.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn said(stage: &Stage) -> Vec<Message> {
  stage.asked(|ask| match ask {
    Ask::Say { message, .. } => Some(message.clone()),
    _ => None,
  })
}

fn done(stage: &Stage) -> Vec<OfGoal> {
  let all = stage.asked(|ask| match ask {
    Ask::Goal { chat, does } => {
      assert_eq!(*chat, CSV);
      Some(does.clone())
    }
    _ => None,
  });
  stage.forget_asked();
  all
}

fn not_yet() -> Checked {
  Checked {
    condition: "All tests pass".into(),
    by: By::Command {
      command: "cargo test".into(),
      folder: None,
      code: 101,
    },
    holds: false,
    said: PRINTED.into(),
    took: 14_000,
  }
}

fn judged(holds: bool) -> Checked {
  Checked {
    by: By::Model {
      name: "Opus 5.6".into(),
      tokens: 3_100,
    },
    holds,
    said: "The last run has passed.".into(),
    ..not_yet()
  }
}

fn at_work() -> Goal {
  Goal {
    condition: "All tests pass".into(),
    check: Check::Command(Run::in_folder_of_chat("cargo test")),
    state: State::AtWork,
    worked: 0,
    since: Some(now() - 18 * MINUTE),
    last: Some(not_yet()),
  }
}

fn with(goal: Goal) -> Stage {
  let stage = Stage::with(world_with(csv(Far::Fixed)));
  stage.chat(CSV, |chat| chat.goal = Some(goal));
  stage
}

#[test]
fn goal_begins_with_enter_and_stands_above_the_box() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  types(&mut screen, "/goal");
  screen.key("Escape");
  screen.key("Enter");
  screen.settle();
  assert!(said(&stage).is_empty(), "nobody knows yet what is to hold");
  types(&mut screen, GOAL);
  assert!(screen.shows("Works on until this holds"));
  assert!(!screen.is_there("goal"));
  screen.picture("goal-typed");
  screen.key("Enter");
  screen.settle();
  let expected = Message {
    text: GOAL.into(),
    images: Vec::new(),
    command: Some(Command::Goal),
    device: None,
  };
  assert_eq!(said(&stage), [expected]);
  assert_eq!(screen.value(TEXT), "");
  assert!(!screen.shows("Works on until this holds"));
  assert_eq!(line(&screen), "All tests pass less than a minute a model judges");
  let (goal, message_box) = (screen.bounds("goal"), screen.bounds(TEXT));
  assert!(goal.y + goal.height <= message_box.y);
}

#[test]
fn goal_alone_puts_the_condition_into_the_box_to_change_it() {
  let stage = with(at_work());
  let mut screen = opened(&stage);
  types(&mut screen, "/goal");
  screen.key("Escape");
  screen.key("Enter");
  screen.settle();
  assert_eq!(screen.value(TEXT), GOAL);
  assert!(said(&stage).is_empty());
  screen.wait(DOUBLE);
  screen.write(" and no warning is left");
  screen.settle();
  screen.key("Enter");
  screen.settle();
  let said = said(&stage).pop().unwrap();
  assert_eq!(
    (said.text.as_str(), said.command),
    ("/goal All tests pass and no warning is left", Some(Command::Goal))
  );
}

#[test]
fn goal_line_has_pause_go_on_change_and_end() {
  let stage = with(at_work());
  let mut screen = opened(&stage);
  assert_eq!(line(&screen), "All tests pass 18 min · 3 tests fail cargo test");
  presses(&mut screen, "goal-pause");
  assert_eq!(done(&stage), [OfGoal::Pause]);
  assert_eq!(line(&screen), "All tests pass paused cargo test Go on");
  presses(&mut screen, "goal-go-on");
  let [OfGoal::GoOn(with)] = &done(&stage)[..] else {
    panic!()
  };
  assert_eq!(with.account, CLAUDE);

  presses(&mut screen, "goal-more");
  screen.click("goal-change");
  screen.settle();
  assert_eq!(screen.value(TEXT), GOAL);
  assert!(done(&stage).is_empty());
  presses(&mut screen, "goal-more");
  screen.click("goal-change");
  screen.settle();
  assert!(
    screen.shows("something else is in the box"),
    "nothing that was typed is lost"
  );
  screen.click("goal-end");
  screen.settle();
  assert_eq!(done(&stage), [OfGoal::End]);
  assert!(!screen.is_there("goal"));
}

#[test]
fn goal_is_checked_with_a_command_that_ran_in_the_chat() {
  let stage = with(Goal {
    check: Check::ByModel,
    last: None,
    ..at_work()
  });
  stage.chat(CSV, |chat| {
    let below = Run {
      folder: Some("packages/empty".into()),
      ..Run::in_folder_of_chat("cargo test")
    };
    chat.commands = vec![Run::in_folder_of_chat("cargo test"), below];
  });
  let mut screen = opened(&stage);
  presses(&mut screen, "goal-check");
  screen.awaits_id("goal-check-1");
  screen.picture("goal-checks");
  screen.click("goal-check-0");
  screen.settle();
  let of = |folder: Option<&str>| {
    let run = Run {
      folder: folder.map(Into::into),
      ..Run::in_folder_of_chat("cargo test")
    };
    OfGoal::CheckWith(Check::Command(run))
  };
  assert_eq!(done(&stage), [of(None)]);
  assert_eq!(line(&screen), "All tests pass 18 min cargo test");
  presses(&mut screen, "goal-check");
  screen.awaits_id("goal-check-1");
  screen.click("goal-check-1");
  screen.settle();
  assert_eq!(done(&stage), [of(Some("packages/empty"))]);
  assert_eq!(line(&screen), "All tests pass 18 min cargo test in packages/empty");
  screen.picture("goal-checked-in-a-folder");
}

#[test]
fn goal_line_says_why_nobody_works_on_it() {
  let limit = |until| Why::AtLimit {
    account: CLAUDE.into(),
    until: Some(until),
  };
  let stage = with(at_work());
  let mut screen = opened(&stage);
  for (state, says, can_go_on) in [
    (Why::NoProgress, "no progress any more", true),
    (Why::WantsPlan, "waits for a plan that you approve", true),
    (limit(now() - MINUTE), "Claude Code, Work was at its limit", true),
    (
      limit(now() + 60 * MINUTE),
      "Claude Code, Work is at its limit until ",
      false,
    ),
  ] {
    let state = State::StandsStill(state);
    stage.chat(CSV, |chat| chat.goal = Some(Goal { state, ..at_work() }));
    screen.settle();
    assert!(line(&screen).contains(says), "{}", line(&screen));
    assert_eq!(screen.is_there("goal-go-on"), can_go_on, "{says}");
    assert!(screen.is_there("goal-end"));
  }
  for (last, says) in [
    (not_yet(), "All tests pass reached in 34 min"),
    (judged(true), "All tests pass reached, as Opus 5.6 judges"),
  ] {
    let reached = Goal {
      state: State::Reached,
      worked: 34 * MINUTE,
      since: None,
      last: Some(last),
      ..at_work()
    };
    stage.chat(CSV, |chat| chat.goal = Some(reached));
    screen.settle();
    assert_eq!(line(&screen), says);
  }
}

#[test]
fn goal_line_says_that_an_agent_needs_the_person() {
  let stage = Stage::with(world_with(csv(Far::Asked)));
  stage.chat(CSV, |chat| chat.goal = Some(at_work()));
  let mut screen = opened(&stage);
  assert_eq!(line(&screen), "All tests pass waits for your answer cargo test");
  stage.reach(Reach::Fails("access is denied".to_owned()));
  stage.crash();
  screen.until("the runner is gone", |screen| screen.desk.known.is_away());
  screen.settle();
  assert!(
    line(&screen).contains("simpleharness was closed meanwhile"),
    "{}",
    line(&screen)
  );
  assert!(!screen.is_there("goal-go-on"), "nobody is there to go on");
  assert!(shown(&screen).goal.get_untracked().is_some());
}

#[test]
fn goal_stands_in_the_chat_with_a_line_for_each_check() {
  let mut chat = Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0);
  chat.said_as(&Message {
    text: GOAL.into(),
    images: Vec::new(),
    command: Some(Command::Goal),
    device: None,
  });
  chat.begins(&claude());
  chat.text("I begin with the reader.");
  chat.uses("a", "read_file", json!({"path": "src/import/csv.rs"}), "1\ta");
  chat.ends(Ended::Done);
  chat.add(What::Checked(not_yet()));
  chat.begins(&claude());
  chat.text("Three tests still fail. I look at the first.");
  chat.goal = Some(at_work());
  let stage = Stage::with(world_with(chat));
  let mut screen = opened(&stage);
  assert!(screen.shows("Checked the goal"));
  assert!(screen.shows("3 failed"));
  assert!(!screen.shows("test result"), "what it has printed opens with a click");
  screen.picture("goal-at-work");
}
