use simpleharness::known::OpenChat;
use simpleharness_link::chat::{Now, What};
use simpleharness_link::messages::{Ask, With};
use simpleharness_link::task::{Task, TaskState};
use simpleharness_link::turn::Ended;
use simpleharness_link::woken::{Held, OfTask, TaskEnd, Untold};
use simpleharness_ui::presses::DOUBLE;

use crate::support::conversation::{Conversation, who};
use crate::support::later::at_limit;
use crate::support::scene::{self, CSV, FERRY_TIMES, Far, claude, time};
use crate::support::screen::Screen;
use crate::support::stage::Stage;

const TESTS: &str = "cargo test --workspace";
const NOT_TOLD: &str = "Claude Code hasn’t been told.";
const FAILS: &str = "test reads_feed_with_bom ... FAILED\n\ntest result: FAILED. 60 passed; 1 failed; 0 ignored";
const WENT_ON: &str = "Claude Code went on 20 times without a word from you and stopped here.";

fn of_task(task: u32, command: &str, code: i32, seconds: u64, printed: &str) -> OfTask {
  let at = scene::now() - 60_000;
  OfTask {
    task,
    who: who("Claude Code"),
    call: format!("b{task}"),
    command: command.to_owned(),
    begun: at - seconds * 1000,
    ended: Some(TaskEnd {
      code,
      at,
      left_running: false,
    }),
    lines: Vec::new(),
    more_lines: 0,
    printed: printed.to_owned(),
  }
}

fn tests_failed() -> OfTask {
  of_task(1, TESTS, 101, 252, FAILS)
}

fn as_a_task(of: &OfTask) -> Task {
  let TaskEnd { code, at, .. } = of.ended.unwrap();
  Task {
    id: of.task,
    who: of.who.clone(),
    call: of.call.clone(),
    command: of.command.clone(),
    shell: "PowerShell".to_owned(),
    folder: FERRY_TIMES.to_owned(),
    description: None,
    background: true,
    begun: of.begun,
    state: TaskState::Ended { code, at },
  }
}

fn untold(number: u64, of: OfTask, held: Option<Held>) -> Untold {
  Untold {
    number,
    of,
    by: claude(),
    held,
  }
}

fn stopped() -> Option<Held> {
  Some(Held::UntilAWord)
}

/// Its agent has begun the tests and said that it goes on once they are over.
fn has_begun_the_tests() -> Conversation {
  let mut chat = scene::csv(Far::Fixed);
  chat.wait(30);
  chat.said("Run all tests before I commit.");
  chat.begins(&claude());
  chat.text("All tests together take about four minutes. I’ll go on as soon as they are done.");
  chat
}

fn is_over(mut chat: Conversation, how: Ended) -> Stage {
  chat.ends(how);
  chat.ends_at(scene::now());
  Stage::with(scene::world_with(chat))
}

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.open(CSV);
  screen.settle();
  screen
}

fn line(of: &OfTask) -> String {
  format!("task-{}-{}", of.task, of.begun)
}

fn told(stage: &Stage) -> Vec<(u64, Option<With>)> {
  stage.asked(|ask| match ask {
    Ask::TellNow { untold, with, .. } => Some((*untold, with.clone())),
    _ => None,
  })
}

fn shown(screen: &Screen<'_>) -> OpenChat {
  screen.desk.known.shown().get_untracked()
}

#[test]
fn woken_line_stands_where_a_message_would_and_the_agent_goes_on_below_it() {
  let mut chat = has_begun_the_tests();
  chat.ends(Ended::Done);
  chat.wait(252);
  chat.add(What::Woken(vec![tests_failed()]));
  chat.begins(&claude());
  chat.text("One of 61 tests fails: reads_feed_with_bom.");
  chat.ends_at(scene::now());
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  let own = line(&tests_failed());
  let row = format!("{own}-line");
  screen.awaits_id(&row);
  assert_eq!(screen.label(&row), format!("{TESTS} has ended · 1 failed · 4 min 12 s"));
  let lines = screen.text("lines");
  let at = |says: &str| lines.find(says).unwrap_or_else(|| panic!("“{says}” is not in {lines}"));
  assert!(at("as soon as they are done.") < at(TESTS) && at(TESTS) < at("One of 61 tests fails"));
  assert_eq!(
    lines[at(TESTS)..].matches("Claude Code").count(),
    1,
    "who goes on is said again"
  );
  assert!(!screen.shows(NOT_TOLD));
  screen.leave();
  screen.picture("woken-by-a-task");
}

#[test]
fn woken_line_opens_the_pane_of_its_task_or_what_is_known_of_a_task_of_another_runner() {
  let mut chat = has_begun_the_tests();
  chat.ends(Ended::Done);
  chat.add(What::Woken(vec![tests_failed()]));
  chat.begins(&claude());
  chat.ends(Ended::Done);
  let mut task = as_a_task(&tests_failed());
  chat.runs(task.clone());
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  let row = format!("{}-line", line(&tests_failed()));
  screen.awaits_id(&row);
  screen.wait(DOUBLE);
  screen.click(&row);
  screen.awaits_id("output-of-task-1");

  let other = Stage::with(stage.world(|world| {
    let mut world = world.clone();
    let chat = world.chat_mut(CSV).unwrap();
    // Another runner counts from 1 again.
    task.begun += 1;
    chat.tasks = vec![task];
    world
  }));
  let mut screen = opened(&other);
  screen.awaits_id(&row);
  screen.wait(DOUBLE);
  screen.click(&row);
  screen.settle();
  assert!(!screen.is_there("output-of-task-1"));
  assert!(
    screen.shows("test reads_feed_with_bom ... FAILED"),
    "what its agent was told is still there"
  );
  screen.wait(DOUBLE);
  screen.click(&row);
  screen.settle();
  assert!(!screen.shows("test reads_feed_with_bom ... FAILED"));
}

#[test]
fn woken_after_a_stop_is_nobody_until_the_person_says_so() {
  let mut chat = has_begun_the_tests();
  chat.untold = vec![untold(70, tests_failed(), stopped())];
  let stage = is_over(chat, Ended::Stopped);
  let mut screen = opened(&stage);
  screen.awaits(NOT_TOLD);
  assert!(screen.shows("You stopped Claude Code here."));
  let tell = format!("{}-tell", line(&tests_failed()));
  assert_eq!(screen.label(&tell), "Tell it now");
  screen.leave();
  screen.picture("woken-not-told");

  let held = stage.holds(|ask| matches!(ask, Ask::TellNow { .. }));
  screen.wait(DOUBLE);
  screen.click(&tell);
  screen.settle();
  screen.wait(DOUBLE);
  screen.click(&tell);
  held.go();
  screen.until("the agent goes on", |screen| !screen.is_there(&tell));
  assert_eq!(told(&stage), [(70, None)]);
  assert!(!screen.shows(NOT_TOLD));
  let lines = screen.text("lines");
  assert_eq!(lines.matches(TESTS).count(), 1, "it stands there once: {lines}");
  assert!(stage.world(|world| world.chat(CSV).unwrap().listed.now == Now::Working));
}

#[test]
fn woken_after_a_stop_by_try_again_as_well() {
  let mut chat = has_begun_the_tests();
  chat.untold = vec![untold(70, tests_failed(), stopped())];
  let stage = is_over(chat, Ended::Stopped);
  let mut screen = opened(&stage);
  screen.awaits(NOT_TOLD);
  let again = screen.ids("try-again-").remove(0);
  screen.wait(DOUBLE);
  screen.click(&again);
  screen.until("it is tried", |_| {
    !stage
      .asked(|ask| matches!(ask, Ask::TryAgain { .. }).then_some(()))
      .is_empty()
  });
}

#[test]
fn woken_at_a_limit_is_the_agent_with_another_account_that_is_free() {
  let mut chat = has_begun_the_tests();
  let until = time("2026-03-12 16:00");
  chat.untold = vec![untold(70, tests_failed(), Some(Held::Refused(at_limit(Some(until)))))];
  let stage = is_over(chat, Ended::Done);
  stage.change(|world| world.limits[0].account = claude().account);
  let mut screen = opened(&stage);
  screen.awaits("is at its limit until 16:00.");
  let own = line(&tests_failed());
  let names = stage.world(|world| {
    let own = world.settings.account(&claude().account).unwrap().name.clone();
    let mut others = world.settings.accounts.iter();
    let other = others.find(|other| other.agent.name() == "Claude Code" && other.id != claude().account);
    (own, other.unwrap().clone())
  });
  assert!(screen.shows(&format!("The account {} is at its limit until 16:00.", names.0)));
  let tell = format!("{own}-tell");
  screen.until("the other account is known to be free", |screen| {
    screen.label(&tell) == format!("Tell it with {}", names.1.name)
  });
  screen.leave();
  screen.picture("woken-at-the-limit");
  screen.wait(DOUBLE);
  screen.click(&tell);
  screen.until("the agent goes on", |screen| !screen.is_there(&tell));
  let [(70, Some(with))] = &told(&stage)[..] else {
    panic!("{:?}", told(&stage))
  };
  assert_eq!(with.account, names.1.id);
  assert_eq!(shown(&screen).goes_with().unwrap().account, names.1.id);
}

#[test]
fn woken_line_says_when_the_limit_is_over_and_what_else_keeps_its_agent() {
  let mut chat = has_begun_the_tests();
  let until = time("2026-03-12 14:21");
  chat.untold = vec![untold(70, tests_failed(), Some(Held::Refused(at_limit(Some(until)))))];
  let stage = is_over(chat, Ended::Done);
  let mut screen = opened(&stage);
  screen.awaits("is at its limit until 14:21.");
  screen.wait(std::time::Duration::from_secs(61));
  screen.awaits("was at its limit.");

  stage.refuses(
    |ask| matches!(ask, Ask::TellNow { .. }),
    "The folder of this project is gone.",
  );
  let tell = format!("{}-tell", line(&tests_failed()));
  screen.click(&tell);
  screen.awaits("The folder of this project is gone.");
  screen.settle();
  assert!(screen.shows(NOT_TOLD));
  stage.obeys();
  screen.wait(DOUBLE);
  screen.click(&tell);
  screen.until("the agent goes on", |screen| !screen.is_there(&tell));
}

#[test]
fn woken_twenty_times_the_chat_stops_and_says_so() {
  let mut chat = has_begun_the_tests();
  for week in 40..43 {
    chat.wait(350);
    chat.ends(Ended::Done);
    let of = of_task(week, &format!("cargo run -- week {week}"), 0, 348, "No change.");
    chat.add(What::Woken(vec![of]));
    chat.begins(&claude());
    chat.text(&format!("Nothing changes in week {week}."));
  }
  let last = of_task(43, "cargo run -- week 43", 0, 363, "No change.");
  chat.untold = vec![untold(70, last.clone(), Some(Held::Enough(20)))];
  let stage = is_over(chat, Ended::Done);
  let mut screen = opened(&stage);
  screen.awaits(WENT_ON);
  let row = format!("{}-line", line(&last));
  assert_eq!(screen.label(&row), "cargo run -- week 43 has ended · 6 min 3 s");
  let tell = format!("{}-tell", line(&last));
  assert_eq!(screen.label(&tell), "Go on");
  screen.leave();
  screen.picture("woken-enough");
  screen.wait(DOUBLE);
  screen.click(&tell);
  screen.until("the agent goes on", |screen| !screen.shows(WENT_ON));
  assert_eq!(told(&stage), [(70, None)]);
}

#[test]
fn woken_lines_that_one_press_tells_stand_together() {
  let all: Vec<_> = (1..=3)
    .map(|task| of_task(task, &format!("cargo test {task}"), 0, 2, ""))
    .collect();
  let mut chat = has_begun_the_tests();
  chat.untold = (70..)
    .zip(&all)
    .map(|(number, of)| untold(number, of.clone(), stopped()))
    .collect();
  let stage = is_over(chat, Ended::Stopped);
  let mut screen = opened(&stage);
  screen.awaits(NOT_TOLD);
  assert_eq!(screen.text("lines").matches(NOT_TOLD).count(), 1);
  let rows = all
    .iter()
    .map(|of| screen.bounds(&format!("{}-line", line(of))).center().1);
  let rows: Vec<f32> = rows.collect();
  let tell = format!("{}-tell", line(&all[2]));
  assert_eq!(screen.bounds(&tell).center().1, rows[2]);
  assert_eq!(rows[1] - rows[0], 28.0);
  screen.wait(DOUBLE);
  screen.click(&tell);
  screen.until("the agent goes on", |screen| !screen.is_there(&tell));
  assert_eq!(screen.text("lines").matches("cargo test ").count(), 3);
}

#[test]
fn woken_line_that_comes_does_not_move_what_somebody_reads() {
  let mut chat = scene::csv(Far::Passed);
  for round in 0..12 {
    chat.said(&format!("Round {round}"));
    chat.begins(&claude());
    chat.text(&"A line that is long enough to be read for a while. ".repeat(12));
    chat.ends(Ended::Done);
  }
  chat.ends_at(scene::now());
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  screen.scroll("lines", -900.0);
  screen.settle();
  let seen = screen.ids("reply-").into_iter().find(|id| screen.in_view(id)).unwrap();
  let before = screen.bounds(&seen);
  stage.chat(CSV, |chat| chat.untold = vec![untold(70, tests_failed(), stopped())]);
  screen.settle();
  assert_eq!(screen.bounds(&seen), before);
  screen.scroll("lines", 9000.0);
  screen.awaits(NOT_TOLD);
}

#[test]
fn woken_focus_goes_to_the_box_when_the_button_goes() {
  let mut chat = has_begun_the_tests();
  chat.untold = vec![untold(70, tests_failed(), stopped())];
  let stage = is_over(chat, Ended::Stopped);
  let mut screen = opened(&stage);
  screen.awaits(NOT_TOLD);
  let tell = format!("{}-tell", line(&tests_failed()));
  for _ in 0..200 {
    if screen.focus().as_deref() == Some(&*tell) {
      break;
    }
    screen.key("Tab");
  }
  assert_eq!(screen.focus().as_deref(), Some(&*tell));
  screen.wait(DOUBLE);
  screen.key("Enter");
  screen.until("the agent goes on", |screen| !screen.is_there(&tell));
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
}

#[test]
fn woken_chat_is_the_same_for_the_next_runner() {
  let mut chat = has_begun_the_tests();
  chat.untold = vec![untold(70, tests_failed(), stopped())];
  let stage = is_over(chat, Ended::Stopped);
  let mut screen = opened(&stage);
  screen.awaits(NOT_TOLD);
  stage.crash();
  screen.settle();
  assert_eq!(screen.text("lines").matches(TESTS).count(), 1);
  let tell = format!("{}-tell", line(&tests_failed()));
  screen.wait(DOUBLE);
  screen.until("the next runner is told", |screen| {
    if screen.is_there(&tell) {
      screen.click(&tell);
      screen.wait(DOUBLE);
    }
    !screen.is_there(&tell)
  });
}
