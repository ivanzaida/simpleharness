use serde_json::json;
use simpleharness::known::{OpenChat, SignInTo};
use simpleharness_link::chat::{Now, What};
use simpleharness_link::messages::{Ask, With};
use simpleharness_link::task::{Task, TaskState};
use simpleharness_link::turn::Ended;
use simpleharness_link::woken::{Held, OfTask, TaskEnd, Untold};
use simpleharness_ui::presses::DOUBLE;

use crate::agents::{not_installed, signed_out, stands};
use crate::support::conversation::{Conversation, who};
use crate::support::later::at_limit;
use crate::support::scene::{self, CLAUDE, CSV, FERRY_TIMES, Far, PERSONAL, claude, time};
use crate::support::screen::Screen;
use crate::support::stage::Stage;
use crate::support::world::refusal;

const TESTS: &str = "cargo test --workspace";
const NOT_TOLD: &str = "Claude Code hasn’t been told.";
const FAILS: &str = "test reads_feed_with_bom ... FAILED\n\ntest result: FAILED. 60 passed; 1 failed; 0 ignored";
const TELL_NOW: &str = "Tell it now";
const TELL_PERSONAL: &str = "Tell it with Personal";
const WENT_ON: &str = "Claude Code went on 20 times without a word from you and stopped here.";

fn of_task(task: u32, command: &str, code: i32, seconds: u64, printed: &str) -> OfTask {
  let at = scene::now() - 60_000;
  OfTask {
    task,
    who: who("Claude Code"),
    call: format!("b{task}"),
    command: command.to_owned(),
    description: None,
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

pub fn tests_failed() -> OfTask {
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
    from_terminal: false,
  }
}

pub fn untold(number: u64, of: OfTask, held: Option<Held>) -> Untold {
  Untold {
    number,
    of: of.into(),
    by: claude(),
    held,
  }
}

fn stopped() -> Option<Held> {
  Some(Held::UntilAWord)
}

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

fn lines(screen: &mut Screen<'_>, command: &str) -> Vec<String> {
  let ids = screen.ids("woken-").into_iter();
  let ids = ids.filter_map(|id| Some(id.strip_suffix("-line")?.to_owned()));
  let ids: Vec<String> = ids.collect();
  let is_of = |id: &String| screen.label(&format!("{id}-line")).starts_with(command);
  ids.into_iter().filter(is_of).collect()
}

#[track_caller]
fn line(screen: &mut Screen<'_>, command: &str) -> String {
  let mut own = Vec::new();
  screen.until(&format!("one line for {command}"), |screen| {
    own = lines(screen, command);
    own.len() == 1
  });
  own.remove(0)
}

fn of_the_tests(screen: &mut Screen<'_>, part: &str) -> String {
  format!("{}-{part}", line(screen, TESTS))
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
  chat.add(What::Woken(vec![tests_failed().into()]));
  chat.begins(&claude());
  chat.text("One of 61 tests fails: reads_feed_with_bom.");
  chat.ends_at(scene::now());
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  let row = of_the_tests(&mut screen, "line");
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
  chat.add(What::Woken(vec![tests_failed().into()]));
  chat.begins(&claude());
  chat.ends(Ended::Done);
  let mut task = as_a_task(&tests_failed());
  chat.runs(task.clone());
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  let row = of_the_tests(&mut screen, "line");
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
fn woken_line_and_what_was_read_of_a_task_say_its_words_and_open_with_its_command() {
  const SAYS: &str = "Runs all tests";
  let mut chat = has_begun_the_tests();
  let run = json!({"command": TESTS, "description": SAYS, "run_in_background": true});
  chat.uses("b1", "run_command", run, "It runs in the background, as task 1.");
  chat.uses("o1", "task_output", json!({"task": 1}), "60 passed so far");
  chat.text("I wait for the rest.");
  chat.ends(Ended::Done);
  chat.add(What::Woken(vec![tests_failed().into()]));
  chat.begins(&claude());
  let stage = is_over(chat, Ended::Done);
  let mut screen = opened(&stage);
  let woken = line(&mut screen, SAYS);
  let row = format!("{woken}-line");
  assert_eq!(screen.label(&row), format!("{SAYS} has ended · 1 failed · 4 min 12 s"));
  let steps = screen.ids("step-").into_iter();
  let mut reads = steps.filter(|id| screen.label(id).starts_with(&format!("Read the output of {SAYS}")));
  let read = reads.next().unwrap();
  for (row, command, printed) in [
    (&row, format!("{woken}-command"), "test reads_feed_with_bom ... FAILED"),
    (&read, format!("{read}-command"), "60 passed so far"),
  ] {
    screen.wait(DOUBLE);
    screen.click(row);
    screen.settle();
    assert!(screen.text(&command).contains(TESTS), "{command}");
    assert!(screen.shows(printed));
  }
  screen.leave();
  screen.picture("woken-in-the-words-of-the-agent");
}

#[test]
fn woken_after_a_stop_is_nobody_until_the_person_says_so() {
  let mut chat = has_begun_the_tests();
  chat.untold = vec![untold(70, tests_failed(), stopped())];
  let stage = is_over(chat, Ended::Stopped);
  let mut screen = opened(&stage);
  screen.awaits(NOT_TOLD);
  assert!(screen.shows("You stopped Claude Code here."));
  let tell = of_the_tests(&mut screen, "tell");
  assert_eq!(screen.label(&tell), TELL_NOW);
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
  let names = stage.world(|world| {
    let own = world.settings.account(&claude().account).unwrap().name.clone();
    let mut others = world.settings.accounts.iter();
    let other = others.find(|other| other.agent.name() == "Claude Code" && other.id != claude().account);
    (own, other.unwrap().clone())
  });
  assert!(screen.shows(&format!("The account {} is at its limit until 16:00.", names.0)));
  let tell = of_the_tests(&mut screen, "tell");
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
fn woken_agent_is_told_with_its_own_account_once_the_limit_is_over() {
  let mut chat = has_begun_the_tests();
  let until = time("2026-03-12 14:21");
  chat.untold = vec![untold(70, tests_failed(), Some(Held::Refused(at_limit(Some(until)))))];
  let stage = is_over(chat, Ended::Done);
  stage.change(|world| {
    world.limits[0].account = CLAUDE.to_owned();
    world.limits[0].until = Some(until);
  });
  let mut screen = opened(&stage);
  screen.awaits("is at its limit until 14:21.");
  let tell = of_the_tests(&mut screen, "tell");
  screen.until("the other account is known to be free", |screen| {
    screen.label(&tell) == TELL_PERSONAL
  });
  screen.wait(std::time::Duration::from_secs(61));
  screen.awaits("was at its limit.");
  screen.settle();
  assert_eq!(screen.label(&tell), TELL_NOW);
  screen.click(&tell);
  screen.until("the agent goes on", |screen| !screen.is_there(&tell));
  assert_eq!(told(&stage), [(70, None)]);
}

#[test]
fn woken_agent_is_told_with_its_own_account_where_another_one_would_not_help() {
  let gone = "The folder of this project is gone.";
  for (why, says) in [
    (refusal(gone), gone),
    (not_installed(), "The program cannot be found."),
    (at_limit(None), "is at its limit."),
  ] {
    let mut chat = has_begun_the_tests();
    chat.untold = vec![untold(70, tests_failed(), Some(Held::Refused(why.clone())))];
    let stage = is_over(chat, Ended::Done);
    stage.change(|world| world.limits.clear());
    let mut screen = opened(&stage);
    screen.awaits(says);
    screen.settle();
    let tell = of_the_tests(&mut screen, "tell");
    assert_eq!(screen.label(&tell), TELL_NOW, "{says}");

    stage.refuses(|ask| matches!(ask, Ask::TellNow { .. }), "It is still gone.");
    screen.wait(DOUBLE);
    screen.click(&tell);
    screen.awaits("It is still gone.");
    screen.settle();
    assert_eq!(screen.label(&tell), TELL_NOW);
    stage.obeys();
    screen.wait(DOUBLE);
    screen.click(&tell);
    screen.until("the agent goes on", |screen| !screen.is_there(&tell));
    assert_eq!(told(&stage), [(70, None), (70, None)], "{says}");
  }
}

#[test]
fn woken_agent_without_a_sign_in_is_told_with_another_account_until_somebody_signs_in() {
  let mut chat = has_begun_the_tests();
  chat.untold = vec![untold(70, tests_failed(), Some(Held::Refused(signed_out())))];
  let stage = is_over(chat, Ended::Done);
  stage.change(|world| {
    world.limits.clear();
    stands(world, CLAUDE, Err(signed_out()));
  });
  let mut screen = opened(&stage);
  screen.awaits("Nobody is signed in to this account.");
  let tell = of_the_tests(&mut screen, "tell");
  screen.until("the other account is known to be free", |screen| {
    screen.label(&tell) == TELL_PERSONAL
  });
  let to = SignInTo::Account(CLAUDE.to_owned());
  screen.desk.known.sign_in(to.clone());
  screen.settle();
  assert_eq!(screen.label(&tell), TELL_PERSONAL);
  stage.signs_in(&to);
  screen.until("it can be told itself", |screen| screen.label(&tell) == TELL_NOW);
  screen.wait(DOUBLE);
  screen.click(&tell);
  screen.until("the agent goes on", |screen| !screen.is_there(&tell));
  assert_eq!(told(&stage), [(70, None)]);
}

#[test]
fn woken_agent_whose_account_was_removed_is_told_with_another_one() {
  let gone = refusal("This account is no longer there. Take another one.");
  let mut chat = has_begun_the_tests();
  chat.untold = vec![untold(70, tests_failed(), Some(Held::Refused(gone)))];
  let stage = is_over(chat, Ended::Done);
  stage.change(|world| {
    world.limits.clear();
    world.settings.accounts.retain(|account| account.id != CLAUDE);
  });
  let mut screen = opened(&stage);
  screen.awaits("This account is no longer there.");
  let tell = of_the_tests(&mut screen, "tell");
  screen.until("the other account is known to be free", |screen| {
    screen.label(&tell) == TELL_PERSONAL
  });
  screen.click(&tell);
  screen.until("the agent goes on", |screen| !screen.is_there(&tell));
  let [(70, Some(with))] = &told(&stage)[..] else {
    panic!("{:?}", told(&stage))
  };
  assert_eq!(with.account, PERSONAL);
}

#[test]
fn woken_lines_of_one_task_are_told_apart() {
  let printed = |line: &str| OfTask {
    ended: None,
    lines: vec![line.to_owned()],
    printed: String::new(),
    ..tests_failed()
  };
  let mut chat = has_begun_the_tests();
  for line in ["error 1", "error 2"] {
    chat.ends(Ended::Done);
    chat.add(What::Woken(vec![printed(line).into()]));
    chat.begins(&claude());
  }
  chat.untold = vec![
    untold(70, printed("error 3"), stopped()),
    untold(71, tests_failed(), stopped()),
  ];
  let stage = is_over(chat, Ended::Stopped);
  let mut screen = opened(&stage);
  screen.awaits(NOT_TOLD);
  let all = lines(&mut screen, TESTS);
  let mut others = screen.ids("woken-");
  let many = others.len();
  others.sort();
  others.dedup();
  assert_eq!((all.len(), others.len()), (4, many));

  for (at, own) in all.iter().enumerate() {
    screen.wait(DOUBLE);
    screen.click(&format!("{own}-line"));
    screen.settle();
    let open = all.iter().map(|own| screen.is_there(&format!("{own}-output")));
    let open: Vec<bool> = open.collect();
    assert_eq!(open, (0..4).map(|other| other <= at).collect::<Vec<_>>());
  }
}

#[test]
fn woken_twenty_times_the_chat_stops_and_says_so() {
  let mut chat = has_begun_the_tests();
  for week in 40..43 {
    chat.wait(350);
    chat.ends(Ended::Done);
    let of = of_task(week, &format!("cargo run -- week {week}"), 0, 348, "No change.");
    chat.add(What::Woken(vec![of.into()]));
    chat.begins(&claude());
    chat.text(&format!("Nothing changes in week {week}."));
  }
  let last = of_task(43, "cargo run -- week 43", 0, 363, "No change.");
  chat.untold = vec![untold(70, last.clone(), Some(Held::Enough(20)))];
  let stage = is_over(chat, Ended::Done);
  let mut screen = opened(&stage);
  screen.awaits(WENT_ON);
  let own = line(&mut screen, "cargo run -- week 43");
  let (row, tell) = (format!("{own}-line"), format!("{own}-tell"));
  assert_eq!(screen.label(&row), "cargo run -- week 43 has ended · 6 min 3 s");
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
  let own = lines(&mut screen, "cargo test ");
  let rows = own.iter().map(|own| screen.bounds(&format!("{own}-line")).center().1);
  let rows: Vec<f32> = rows.collect();
  let tell = format!("{}-tell", own[2]);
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
  let tell = of_the_tests(&mut screen, "tell");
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
  let tell = of_the_tests(&mut screen, "tell");
  screen.wait(DOUBLE);
  screen.until("the next runner is told", |screen| {
    if screen.is_there(&tell) {
      screen.click(&tell);
      screen.wait(DOUBLE);
    }
    !screen.is_there(&tell)
  });
}
