use std::time::Duration;

use lurq::app::events::MouseButton;
use lurq::components::Column;
use lurq::node::dimension::Dimension;
use serde_json::json;
use simpleharness::desk::Desk;
use simpleharness::place::{Pane, Place};
use simpleharness::side::helpers::{HelperTask, HelperTaskProps, Helpers, HelpersProps};
use simpleharness::side::tasks::{Tasks, TasksProps};
use simpleharness_link::helper::Terms;
use simpleharness_link::messages::{Ask, Reply, ReplyPicture};
use simpleharness_link::task::{Task, TaskState};
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Ended, Failure, FailureKind, HelperNews};
use simpleharness_ui::pane::{self, Sum};
use simpleharness_ui::presses::TO_SEE_IT;

use crate::support::conversation::{Conversation, helper, who};
use crate::support::scene::{self, CSV, FERRY_TIMES, Far, PARSER, claude, csv, csv_server_runs, deepseek_flash};
use crate::support::screen::Screen;
use crate::support::stage::{Reach, Stage};

const SIZE: (u32, u32) = (520, 848);
const NARROW: (u32, u32) = (480, 500);
const ALL: Dimension = Dimension::Pct(100.0);
const SECOND: Duration = Duration::from_secs(1);

const SERVER: &str = "cargo run -- serve";

fn page_with(stage: &Stage, size: (u32, u32)) -> Screen<'_> {
  Screen::of(stage, size, |ctx| {
    let desk = Desk::of(ctx);
    let (chat, opened) = (desk.known.shown().get(), desk.side.opened().get());
    let shown = opened.shown().map(|open| {
      let key = chat.identity.to_string();
      let works = match *open {
        Pane::Helpers { helper } => ctx.mount_keyed::<Helpers>(&key, HelpersProps { chat, helper }),
        Pane::Tasks { .. } => ctx.mount_keyed::<Tasks>(&key, TasksProps { chat }),
        _ => unreachable!("no other pane is opened here"),
      };
      pane::pane(Sum::default()).holds(works)
    });
    Column::new().id("side").size(ALL, ALL).with_children(shown).into()
  })
}

fn page<'s>(stage: &'s Stage, pane: Pane) -> Screen<'s> {
  let mut screen = page_with(stage, SIZE);
  screen.open(CSV);
  opens(&mut screen, pane);
  screen
}

fn opens(screen: &mut Screen, pane: Pane) {
  screen.desk.side.open(pane);
  screen.settle();
  screen.wait(TO_SEE_IT);
}

fn helpers(helper: Option<u32>) -> Pane {
  Pane::Helpers { helper }
}

fn tasks(task: Option<u32>) -> Pane {
  Pane::Tasks { task, begun: None }
}

fn stage_with(chat: Conversation) -> Stage {
  Stage::with(scene::world_with(chat))
}

/// Without the symbols, which are letters of a font of their own.
fn says(screen: &Screen, id: &str) -> String {
  let is_symbol = |char| ('\u{e000}'..='\u{f8ff}').contains(&char);
  let text = screen.text(id).replace(is_symbol, "");
  text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_stopped(screen: &Screen, row: &str) -> bool {
  let says = says(screen, row);
  says.contains("stopped by you") || says.ends_with("Stopped")
}

fn is_chosen(screen: &mut Screen, id: &str) -> bool {
  screen.said(id, "a11y_selected").as_deref() == Some("true")
}

fn is_busy(screen: &mut Screen, id: &str) -> bool {
  screen.said(id, "a11y_busy").as_deref() == Some("true")
}

fn hands_over(chat: &mut Conversation, number: u32, name: &str) {
  let call = format!("d{number}");
  chat.calls(&call, "delegate", json!({"name": name}));
  chat.helps(
    number,
    HelperNews::Begun {
      by: deepseek_flash(),
      name: name.to_owned(),
      task: format!("Do what {name} says."),
      call,
      terms: Box::new(Terms {
        works_for: Some(claude()),
        ..Terms::default()
      }),
    },
  );
}

pub fn helps(chat: &mut Conversation, number: u32, name: &str, ended: Option<Ended>) {
  hands_over(chat, number, name);
  chat.wait(75);
  if let Some(ended) = ended {
    chat.helps(number, HelperNews::Ended(ended));
  }
}

fn failed() -> Ended {
  Ended::Failed(Failure {
    kind: FailureKind::Other,
    told: Told::said("It ran out of words."),
  })
}

fn with_helpers(all: impl IntoIterator<Item = (u32, &'static str, Option<Ended>)>) -> Conversation {
  let mut chat = csv(Far::Found);
  for (number, name, ended) in all {
    helps(&mut chat, number, name, ended);
  }
  chat.ends_at(scene::now());
  chat
}

fn task(id: u32, command: &str, state: TaskState) -> Task {
  Task {
    id,
    who: who("Codex"),
    call: format!("t{id}"),
    command: command.to_owned(),
    shell: "PowerShell".to_owned(),
    folder: FERRY_TIMES.to_owned(),
    description: None,
    background: true,
    begun: scene::now() - 180_000,
    state,
    from_terminal: false,
  }
}

fn with_tasks(all: impl IntoIterator<Item = Task>) -> Conversation {
  let mut chat = csv(Far::Passed);
  chat.tasks.clear();
  for task in all {
    chat.runs(task);
  }
  chat
}

fn stopped(stage: &Stage) -> Vec<(&'static str, u32)> {
  stage.asked(|ask| match ask {
    Ask::StopHelper { helper, .. } => Some(("helper", *helper)),
    Ask::StopTask { task, .. } => Some(("task", *task)),
    _ => None,
  })
}

fn followed(stage: &Stage) -> Vec<(u32, u64)> {
  stage.asked(|ask| match ask {
    Ask::Output { task, from, .. } => Some((*task, *from)),
    _ => None,
  })
}

fn loses_the_runner(screen: &mut Screen) {
  screen.stage.reach(Reach::Fails("The runner is not there.".to_owned()));
  screen.stage.cut();
  let known = screen.desk.known.clone();
  screen.until("the runner is away", |screen| {
    screen.wait(SECOND);
    known.is_away()
  });
}

fn finds_the_runner(screen: &mut Screen) {
  screen.stage.reach(Reach::Works);
  let known = screen.desk.known.clone();
  known.try_again();
  screen.until("the runner is there", |_| known.is_there());
  screen.settle();
}

#[test]
fn helpers_that_work_come_first() {
  let chat = with_helpers([
    (1, "tests", Some(Ended::Done)),
    (2, "docs", Some(failed())),
    (3, "changelog", Some(Ended::Stopped)),
    (4, "review", None),
  ]);
  let stage = stage_with(chat);
  let mut screen = page(&stage, helpers(None));
  assert_eq!(
    screen.ids("pane-helper-"),
    ["pane-helper-4", "pane-helper-2", "pane-helper-1", "pane-helper-3"]
  );
  assert_eq!(says(&screen, "pane-helper-4"), "review · DeepSeek 1 min Stop");
  assert_eq!(says(&screen, "pane-helper-2"), "docs · DeepSeek failed Go on");
  assert_eq!(says(&screen, "pane-helper-1"), "tests · DeepSeek done");
  assert_eq!(
    says(&screen, "pane-helper-3"),
    "changelog · DeepSeek stopped by you Go on"
  );
  assert!(is_chosen(&mut screen, "pane-helper-4"));
  screen.wait(45 * SECOND);
  assert_eq!(says(&screen, "pane-helper-4"), "review · DeepSeek 2 min Stop");
}

#[test]
fn helpers_and_tasks_are_busy_until_they_are_stopped() {
  let mut chat = with_helpers([(1, "tests", None)]);
  chat.runs(task(2, SERVER, TaskState::Running));
  let stage = stage_with(chat);
  for (pane, row, work) in [
    (helpers(None), "pane-helper-1", ("helper", 1)),
    (tasks(None), "pane-task-2", ("task", 2)),
  ] {
    let mut screen = page(&stage, pane.clone());
    let stop = format!("stop-{row}");
    let news = stage.holds_news();
    stage.forget_asked();
    screen.click(&stop);
    screen.click(&stop);
    screen.until("the runner is asked", |_| !stopped(&stage).is_empty());
    screen.settle();
    assert!(is_busy(&mut screen, &stop), "the news is still on its way");
    screen.desk.side.close(&pane);
    screen.settle();
    assert!(!screen.is_there(row));
    opens(&mut screen, pane);
    assert!(is_busy(&mut screen, &stop), "also if one looks away meanwhile");
    screen.click(&stop);
    news.go();
    screen.until("it is stopped", |screen| is_stopped(screen, row));
    assert!(!screen.is_there(&stop));
    assert_eq!(stopped(&stage), [work]);
  }
}

#[test]
fn helpers_and_tasks_stay_under_the_pointer_when_they_are_stopped() {
  let mut chat = with_helpers([(1, "tests", None), (2, "review", None)]);
  chat.runs(task(1, SERVER, TaskState::Running));
  chat.runs(task(2, "cargo watch", TaskState::Running));
  let stage = stage_with(chat);
  for (pane, rows, work) in [
    (helpers(None), "pane-helper-", ("helper", 1)),
    (tasks(None), "pane-task-", ("task", 1)),
  ] {
    let mut screen = page(&stage, pane.clone());
    let [first, second] = [1, 2].map(|number| format!("{rows}{number}"));
    let (x, y) = screen.bounds(&format!("stop-{first}")).center();
    stage.forget_asked();
    screen.click_at(x, y, MouseButton::Left, 1);
    screen.until("it is stopped", |screen| is_stopped(screen, &first));
    screen.click_at(x, y, MouseButton::Left, 1);
    screen.settle();
    assert_eq!(stopped(&stage), [work]);
    assert_eq!(screen.ids(rows), [first.clone(), second.clone()]);
    screen.leave();
    assert_eq!(screen.ids(rows), [second.clone(), first.clone()]);

    screen.wait(TO_SEE_IT);
    screen.click(&format!("stop-{second}"));
    screen.until("it is stopped", |screen| is_stopped(screen, &second));
    assert_eq!(screen.ids(rows), [second.clone(), first.clone()]);
    screen.desk.side.close(&pane);
    screen.settle();
    opens(&mut screen, pane);
    assert_eq!(screen.ids(rows), [first, second], "it is opened again");
  }
}

#[test]
fn helpers_say_in_their_row_why_one_was_not_stopped() {
  let mut chat = with_helpers([(1, "tests", None), (2, "review", None)]);
  chat.runs(task(2, SERVER, TaskState::Running));
  let stage = stage_with(chat);
  for (pane, row) in [(helpers(None), "pane-helper-2"), (tasks(None), "pane-task-2")] {
    let mut screen = page(&stage, pane);
    let stop = format!("stop-{row}");
    let why = "The runner is about to end.";
    stage.refuses(|ask| matches!(ask, Ask::StopHelper { .. } | Ask::StopTask { .. }), why);
    screen.click(&stop);
    screen.awaits(why);
    let below = screen.bounds(row);
    assert!(!is_busy(&mut screen, &stop));
    assert_eq!(below.height, 36.0);
    screen.picture(&format!("{row}-not-stopped"));
    stage.obeys();
    screen.click(&stop);
    screen.until("it is stopped", |screen| is_stopped(screen, row));
    assert!(!screen.shows(why));
  }
}

#[test]
fn helpers_can_not_be_stopped_without_a_runner() {
  let stage = stage_with(with_helpers([(1, "tests", None), (2, "review", None)]));
  let mut screen = page(&stage, helpers(None));
  while screen.focus().as_deref() != Some("stop-pane-helper-1") {
    screen.key("Tab");
  }
  stage.forget_asked();
  loses_the_runner(&mut screen);
  assert_eq!(screen.focus().as_deref(), Some("pane-helper-1"));
  assert_eq!(screen.ids("stop-"), [""; 0]);
  let row = "review · DeepSeek broke off Go on";
  assert_eq!(says(&screen, "pane-helper-2"), row);
  screen.wait(SECOND);
  assert_eq!(says(&screen, "pane-helper-2"), row, "no seconds go on");
  screen.click("pane-helper-2");
  assert!(is_chosen(&mut screen, "pane-helper-2"), "one can still look");
  finds_the_runner(&mut screen);
  assert_eq!(stopped(&stage), []);
  screen.settle();
  screen.wait(TO_SEE_IT);
  screen.click("stop-pane-helper-1");
  screen.until("it is stopped", |screen| is_stopped(screen, "pane-helper-1"));
}

#[test]
fn helpers_can_be_stopped_again_when_they_get_more_to_do() {
  let stage = stage_with(with_helpers([(1, "tests", None)]));
  let mut screen = page(&stage, helpers(None));
  screen.click("stop-pane-helper-1");
  screen.until("it is stopped", |screen| !screen.is_there("stop-pane-helper-1"));
  screen.wait(SECOND);
  stage.chat(CSV, |chat| hands_over(chat, 1, "tests"));
  screen.awaits_id("stop-pane-helper-1");
  assert!(!is_busy(&mut screen, "stop-pane-helper-1"));
  screen.wait(TO_SEE_IT);
  screen.click("stop-pane-helper-1");
  screen.until("it is stopped", |screen| !screen.is_there("stop-pane-helper-1"));
  assert_eq!(stopped(&stage), [("helper", 1), ("helper", 1)]);
}

#[test]
fn helpers_show_the_first_until_one_is_chosen() {
  let stage = stage_with(with_helpers([
    (1, "tests", Some(Ended::Done)),
    (2, "review", None),
    (3, "docs", None),
  ]));
  let mut screen = page(&stage, helpers(None));
  assert!(is_chosen(&mut screen, "pane-helper-2"));
  stage.chat(CSV, |chat| chat.helps(2, HelperNews::Ended(Ended::Done)));
  screen.until("it is over", |screen| !screen.is_there("stop-pane-helper-2"));
  assert_eq!(
    screen.ids("pane-helper-"),
    ["pane-helper-3", "pane-helper-1", "pane-helper-2"]
  );
  assert!(is_chosen(&mut screen, "pane-helper-2"), "what one reads stays");
  screen.wait(TO_SEE_IT);
  screen.click("pane-helper-1");
  assert!(is_chosen(&mut screen, "pane-helper-1") && !is_chosen(&mut screen, "pane-helper-2"));
  assert_eq!(*screen.desk.side.opened().get_untracked().tabs, [helpers(Some(1))]);
  opens(&mut screen, helpers(Some(3)));
  assert!(is_chosen(&mut screen, "pane-helper-3"), "as from its step in the chat");
}

#[test]
fn helpers_can_be_chosen_and_stopped_with_the_keyboard() {
  let stage = stage_with(with_helpers([(1, "tests", None), (2, "review", None)]));
  let mut screen = page(&stage, helpers(None));
  while screen.focus().as_deref() != Some("pane-helper-2") {
    screen.key("Tab");
  }
  screen.key("Enter");
  assert!(is_chosen(&mut screen, "pane-helper-2"));
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("stop-pane-helper-2"));
  screen.key("Enter");
  screen.until("it is stopped", |screen| !screen.is_there("stop-pane-helper-2"));
  assert_eq!(screen.focus().as_deref(), Some("pane-helper-2"));
}

#[test]
fn helpers_and_tasks_say_that_there_are_none() {
  let mut chat = csv(Far::Found);
  chat.runs(Task {
    background: false,
    ..task(1, "cargo test", TaskState::Running)
  });
  let stage = stage_with(chat);
  let mut screen = page(&stage, helpers(None));
  assert!(screen.shows("No helpers yet"));
  opens(&mut screen, tasks(None));
  assert!(screen.shows("Nothing runs in the background"));
  assert!(!screen.shows("cargo test"), "an agent waited for this one");
  screen.desk.places.go(Place::NewChat { project: None });
  opens(&mut screen, helpers(None));
  assert!(screen.shows("No helpers yet"));
}

#[test]
fn helpers_say_that_one_is_no_longer_there() {
  let stage = stage_with(with_helpers([(1, "tests", Some(Ended::Done))]));
  let mut screen = page(&stage, helpers(Some(7)));
  assert!(screen.shows("This helper is no longer there"));
  screen.click("pane-helper-1");
  assert!(!screen.shows("This helper is no longer there"));
  let stage = stage_with(csv(Far::Found));
  let mut screen = page(&stage, helpers(Some(7)));
  assert!(screen.shows("This helper is no longer there"));
}

#[test]
fn helpers_show_what_a_helper_was_asked_to_do() {
  let stage = Stage::new();
  let mut screen = Screen::of(&stage, SIZE, |ctx| {
    let task = HelperTaskProps {
      from: "Claude Code".into(),
      text: "Add tests for read_rows.\nDon\u{202e}’t run them.".into(),
      is_later: false,
    };
    let task = ctx.mount::<HelperTask>(task);
    Column::new().id("task").width(ALL).child(task).into()
  });
  let shown = says(&screen, "task");
  assert!(
    shown.starts_with("Task from Claude Code Add tests for read_rows. Don"),
    "{shown}"
  );
  assert!(!screen.texts().contains('\u{202e}'));
}

#[test]
fn helpers_name_each_command_in_the_background() {
  let at = scene::now() - 60_000;
  let waited_for = Task {
    background: false,
    ..task(1, "cargo test", TaskState::Running)
  };
  let watches = Task {
    who: helper("DeepSeek", "Claude Code", 1),
    ..task(5, "cargo watch", TaskState::Running)
  };
  let stage = stage_with(with_tasks([
    waited_for,
    task(2, "cargo build", TaskState::Ended { code: 0, at }),
    task(3, "npm start", TaskState::Ended { code: 1, at }),
    task(4, "npm run dev &", TaskState::LeftRunning { code: 0, at }),
    watches,
    task(6, "cargo doc", TaskState::Stopped { at }),
  ]));
  let mut screen = page(&stage, tasks(None));
  assert_eq!(
    screen.ids("pane-task-"),
    [
      "pane-task-4",
      "pane-task-5",
      "pane-task-3",
      "pane-task-2",
      "pane-task-6"
    ]
  );
  assert_eq!(
    says(&screen, "pane-task-4"),
    "npm run dev & · Codex Programs still run Stop"
  );
  assert_eq!(
    says(&screen, "pane-task-5"),
    "cargo watch · DeepSeek, for Claude Code 3 min Stop"
  );
  assert_eq!(says(&screen, "pane-task-3"), "npm start · Codex Failed");
  assert_eq!(says(&screen, "pane-task-2"), "cargo build · Codex 2 min");
  assert_eq!(says(&screen, "pane-task-6"), "cargo doc · Codex Stopped");
  assert!(is_chosen(&mut screen, "pane-task-4"));
}

#[test]
fn helpers_follow_what_a_command_prints() {
  let mut chat = with_tasks([
    task(1, SERVER, TaskState::Running),
    task(2, "cargo watch", TaskState::Running),
  ]);
  chat.prints(1, "Listening\n");
  chat.prints(2, "Watching\n");
  let stage = stage_with(chat);
  let mut screen = page(&stage, tasks(None));
  screen.awaits("Listening");
  assert!(!screen.shows("Watching"));
  stage.chat(CSV, |chat| chat.prints(1, "GET /routes\n"));
  screen.awaits("GET /routes");
  assert!(followed(&stage).iter().all(|(task, _)| *task == 1));

  screen.click("pane-task-2");
  screen.awaits("Watching");
  assert!(!screen.shows("Listening"));
  let news = stage.holds_news();
  stage.chat(CSV, |chat| {
    chat.prints(2, "Built\n");
    chat.is_over(2, 0);
  });
  screen.awaits("Built");
  news.go();
  screen.until("it is over", |screen| !screen.is_there("stop-pane-task-2"));
  assert!(screen.shows("Watching") && screen.shows("Built"));
  let many = followed(&stage).len();
  screen.wait(3 * SECOND);
  assert_eq!(followed(&stage).len(), many, "there is nothing more to ask for");
}

#[test]
fn helpers_and_agents_say_what_their_commands_do() {
  let explained = |id, command: &str, who| Task {
    who,
    description: Some("Looks at it".to_owned()),
    ..task(id, command, TaskState::Running)
  };
  let stage = stage_with(with_tasks([
    explained(1, SERVER, who("Codex")),
    explained(2, "cargo watch", helper("DeepSeek", "Codex", 1)),
    task(3, "npm test", TaskState::Running),
  ]));
  let mut screen = page(&stage, tasks(None));
  assert_eq!(says(&screen, "pane-task-1"), "Looks at it · Codex 3 min Stop");
  assert!(!screen.shows("cargo watch"));
  for (row, said, command) in [
    ("pane-task-1", Some("Codex: Looks at it"), SERVER),
    ("pane-task-2", Some("DeepSeek, for Codex: Looks at it"), "cargo watch"),
    ("pane-task-3", None, "npm test"),
  ] {
    screen.hover(row);
    screen.wait(SECOND);
    screen.wait(SECOND);
    assert!(screen.shows(command), "{row}");
    assert!(said.is_none_or(|said| screen.shows(said)), "{row}");
    screen.leave();
    screen.hover("output-of-task-1-command-copy");
    screen.wait(SECOND);
  }
}

#[test]
fn helpers_keep_the_output_of_a_command_that_is_gone() {
  let mut chat = with_tasks([task(1, SERVER, TaskState::Running)]);
  chat.prints(1, "Listening\n");
  let stage = stage_with(chat);
  let mut screen = page(&stage, tasks(Some(1)));
  screen.awaits("Listening");
  screen.click("stop-pane-task-1");
  screen.until("it is stopped", |screen| !screen.is_there("stop-pane-task-1"));
  let begun = scene::now();
  stage.crash();
  stage.chat(CSV, |chat| {
    chat.tasks.clear();
    chat.printed.clear();
  });
  screen.until("it is gone", |screen| {
    screen.wait(SECOND);
    !screen.is_there("pane-task-1")
  });
  assert!(screen.shows("Listening"));

  stage.chat(CSV, |chat| {
    chat.runs(Task {
      begun,
      ..task(1, "npm start", TaskState::Running)
    });
    chat.prints(1, "Compiled\n");
  });
  screen.awaits("Compiled");
  assert!(!screen.shows("Listening"), "a new runner counts from 1 again");
  assert!(!is_busy(&mut screen, "stop-pane-task-1"));
}

#[test]
fn helpers_do_not_take_another_command_for_the_chosen_one_that_had_its_number() {
  let mut chat = with_tasks([
    task(1, "cargo doc", TaskState::Running),
    task(2, SERVER, TaskState::Running),
  ]);
  chat.prints(2, "Listening\n");
  let stage = stage_with(chat);
  let mut screen = page(&stage, tasks(None));
  screen.click("pane-task-2");
  screen.awaits("Listening");
  stage.crash();
  stage.chat(CSV, |chat| {
    chat.runs(Task {
      begun: scene::now(),
      ..task(2, "npm start", TaskState::Running)
    });
    chat.prints(2, "Compiled by the next one\n");
  });
  screen.until("the next runner has told its tasks", |screen| {
    screen.wait(SECOND);
    screen.is_there("pane-task-2") && screen.text("pane-task-2").contains("npm start")
  });
  screen.settle();
  assert!(screen.shows("Listening") && !screen.shows("Compiled"));
  assert!(!is_chosen(&mut screen, "pane-task-2"));
  screen.wait(TO_SEE_IT);
  screen.click("pane-task-2");
  screen.awaits("Compiled");
  assert!(!screen.shows("Listening") && is_chosen(&mut screen, "pane-task-2"));
}

fn stage_with_a_server() -> Stage {
  let stage = stage_with(with_tasks([task(1, SERVER, TaskState::Running)]));
  stage.chat(CSV, |chat| {
    chat.printed.clear();
    chat.prints(1, "old\n");
  });
  stage
}

fn has_read_it_and_left(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.open(CSV);
  opens(&mut screen, tasks(Some(1)));
  screen.awaits_id("output-of-task-1");
  screen.until("it is read", |screen| screen.text("output-of-task-1").contains("old"));
  opens(&mut screen, helpers(None));
  screen.open(PARSER);
  screen.settle();
  screen
}

#[test]
fn helpers_ask_for_no_output_before_the_list_of_this_look_is_there() {
  let stage = stage_with_a_server();
  let mut screen = has_read_it_and_left(&stage);
  stage.chat(CSV, |chat| {
    chat.tasks.clear();
    chat.printed.clear();
    chat.runs(Task {
      begun: scene::now(),
      ..task(1, "npm start", TaskState::Running)
    });
    chat.prints(1, "one, two, three\n");
  });
  let before = followed(&stage).len();
  let news = stage.holds_news();
  screen.open(CSV);
  screen.desk.side.goes_to(tasks(Some(1)));
  screen.awaits_id("output-of-task-1");
  screen.settle();
  screen.wait(3 * SECOND);
  screen.settle();
  assert_eq!(
    followed(&stage)[before..],
    [],
    "the runner has only said that it is open"
  );
  news.go();
  screen.until("the new one is read", |screen| screen.shows("one, two, three"));
  assert!(!screen.text("output-of-task-1").contains("old"));
  assert_eq!(followed(&stage)[before], (1, 0));
}

#[test]
fn helpers_never_go_on_with_the_output_of_another_command_that_has_the_number_now() {
  let stage = stage_with_a_server();
  let mut screen = has_read_it_and_left(&stage);

  stage.crash();
  stage.chat(CSV, |chat| {
    chat.runs(Task {
      begun: scene::now(),
      background: false,
      ..task(1, "cargo test", TaskState::Running)
    });
    chat.prints(1, "one, two, three\n");
  });
  let known = screen.desk.known.clone();
  screen.until("the next runner is there", |screen| {
    screen.wait(SECOND);
    known.is_there()
  });
  let before = followed(&stage).len();
  screen.open(CSV);
  screen.desk.side.goes_to(tasks(Some(1)));
  screen.awaits_id("output-of-task-1");
  screen.settle();
  screen.wait(3 * SECOND);
  screen.settle();
  let printed = screen.text("output-of-task-1");
  assert!(printed.contains("old") && !printed.contains("three"), "{printed}");
  assert_eq!(followed(&stage)[before..], []);
}

#[test]
fn helpers_show_the_command_of_a_task_that_has_words_above_its_output() {
  let says = Task {
    description: Some("Starts the server".to_owned()),
    ..task(1, SERVER, TaskState::Running)
  };
  let mut chat = with_tasks([says, task(2, "cargo doc", TaskState::Running)]);
  chat.prints(1, "Listening\n");
  let stage = stage_with(chat);
  let mut screen = page(&stage, tasks(Some(1)));
  screen.awaits("Listening");
  assert!(screen.text("pane-task-1").contains("Starts the server"));
  let (command, output) = (
    screen.bounds("output-of-task-1-command"),
    screen.bounds("output-of-task-1"),
  );
  assert!(screen.text("output-of-task-1-command").contains(SERVER));
  assert!(command.y + command.height <= output.y && output.height > 100.0);
  screen.picture("tasks-with-words");
  screen.click("pane-task-2");
  screen.settle();
  assert!(screen.text("output-of-task-2-command").contains("cargo doc"));
}

#[test]
fn helpers_show_every_line_of_a_command_without_words_but_no_line_of_a_script() {
  let lines = "cd pages\ncargo doc";
  let blank = Task {
    description: Some(" \n".to_owned()),
    ..task(1, lines, TaskState::Running)
  };
  let of_helper = Task {
    who: helper("DeepSeek", "Codex", 1),
    ..task(2, lines, TaskState::Running)
  };
  let of_script = Task {
    who: who("/pages"),
    shell: String::new(),
    ..task(3, "git grep \"$HOME\"", TaskState::Running)
  };
  let stage = stage_with(with_tasks([blank, of_helper, of_script]));
  let mut screen = page(&stage, tasks(Some(1)));
  for task in [1, 2] {
    screen.click(&format!("pane-task-{task}"));
    screen.settle();
    let command = format!("output-of-task-{task}-command");
    assert!(screen.text(&command).contains(lines), "{}", screen.text(&command));
    screen.click(&format!("{command}-copy"));
    assert_eq!(screen.copied().as_deref(), Some(lines));
  }
  screen.click("pane-task-3");
  screen.settle();
  assert!(screen.is_there("output-of-task-3") && !screen.is_there("output-of-task-3-command"));
}

#[test]
fn helpers_and_what_they_do_have_room_with_names_of_any_length() {
  let long = format!("cargo test{}", " --test csv_rows".repeat(250));
  assert!(long.len() > 4000);
  let mut chat = with_helpers([
    (1, "a review of all departures and arrivals between the islands", None),
    (2, "בדיקות של לוחות הזמנים", None),
    (3, "not\u{202e}es", None),
  ]);
  chat.runs(task(4, &long, TaskState::Running));
  chat.runs(task(5, "echo \u{202e}olleh", TaskState::Running));
  chat.prints(4, &"departures_and_arrivals_".repeat(100));
  let stage = stage_with(chat);
  for (pane, name) in [(helpers(None), "helpers-long"), (tasks(None), "tasks-long")] {
    let mut screen = page_with(&stage, NARROW);
    screen.open(CSV);
    opens(&mut screen, pane);
    screen.until("all is there", |screen| {
      name == "helpers-long" || screen.shows("departures_and_arrivals_")
    });
    let out = screen.sticks_out_of("side");
    assert!(out.is_empty(), "{out:#?}");
    assert!(!screen.texts().contains('\u{202e}'));
    screen.picture(name);
  }
}

#[test]
fn helpers_show_the_task_the_steps_and_the_answer_of_the_chosen_one() {
  let mut chat = csv(Far::Passed);
  chat.said("Go on.");
  chat.begins(&claude());
  helps(&mut chat, 2, "review", None);
  chat.as_helper(2, |chat| chat.text("The names are in order."));
  chat.ends_at(scene::now());
  let stage = stage_with(chat);
  let mut screen = page(&stage, helpers(Some(1)));
  let below = says(&screen, "side");
  let at = |text: &str| below.find(text).unwrap_or_else(|| panic!("{text} is not in {below}"));
  let order = [
    "tests · DeepSeek",
    "Task from Claude Code Add tests for read_rows",
    "deepseek-flash",
    "Explored 2 files",
    "Wrote csv_rows.rs",
    "I added three tests in tests/csv_rows.rs",
  ];
  let places = order.map(at);
  assert!(places.is_sorted(), "{places:?} in {below}");
  assert!(!screen.shows("The names are in order."));
  screen.click("pane-helper-2");
  screen.awaits("The names are in order.");
  assert!(screen.shows("Do what review says.") && !screen.shows("I added three tests"));
}

#[test]
fn helpers_show_the_pictures_of_the_chosen_one() {
  let mut chat = with_helpers([(1, "tests", None), (2, "review", None)]);
  chat.as_helper(2, |chat| chat.text("![Desert](desert.png)"));
  let stage = stage_with(chat);
  stage.answers(|ask| match ask {
    Ask::ReplyPicture { .. } => Some(Ok(Reply::ReplyPicture(ReplyPicture::Local {
      image: scene::photo(),
      folder: "review".into(),
    }))),
    _ => None,
  });
  let mut screen = page(&stage, helpers(Some(2)));
  let id = |screen: &Screen| screen.ids("reply-").into_iter().find(|id| id.ends_with("-picture-1"));
  screen.until("the picture is there", |screen| {
    id(screen).is_some_and(|id| screen.said(&id, "a11y_role").as_deref() == Some("button"))
  });
  let asked = stage.asked(|ask| match ask {
    Ask::ReplyPicture { helper, address, .. } => Some((*helper, address.clone())),
    _ => None,
  });
  assert_eq!(asked, [(Some(2), "desert.png".to_owned())]);
}

#[test]
fn helpers_scroll_their_list_and_what_is_below_by_themselves() {
  let mut chat = with_helpers((1..=20).map(|number| (number, "tests", None)));
  chat.as_helper(1, |chat| {
    for number in 1..=60 {
      chat.uses(
        &format!("s{number}"),
        "search",
        json!({"pattern": "row"}),
        "src/import/csv.rs",
      );
      chat.text(&format!("This is thought number {number}."));
    }
  });
  let stage = stage_with(chat);
  let mut screen = page(&stage, helpers(None));
  screen.click("more-pane-helper");
  screen.until("the last is seen", |screen| screen.shows("This is thought number 60."));
  let (side, edge) = (screen.bounds("side"), screen.bounds("lines-of-1").y);
  assert!(edge < side.height * 0.6, "what is below has its room: {edge}");
  assert!(screen.bounds("pane-helper-1").y >= 0.0 && screen.bounds("pane-helper-20").y > edge);
  screen.scroll("pane-helper-1", 10_000.0);
  screen.settle();
  assert!(screen.bounds("pane-helper-1").y < 0.0 && screen.bounds("pane-helper-20").y < edge);
  assert!(screen.shows("This is thought number 60."));
  screen.scroll("lines-of-1", -100_000.0);
  screen.settle();
  assert!(screen.shows("Do what tests says.") && screen.bounds("pane-helper-20").y < edge);
}

#[test]
fn helpers_and_tasks_are_scrolled_as_before_after_another_chat() {
  let mut chat = with_helpers([(1, "tests", None), (2, "docs", None)]);
  chat.as_helper(2, |chat| {
    (1..=60).for_each(|number| chat.text(&format!("This is thought number {number}.")))
  });
  let long = "that is too long for the pane ".repeat(5);
  for task in 1..=2 {
    chat.runs(self::task(task, SERVER, TaskState::Running));
    let lines = (1..=900).map(|line| format!("line {line} {}\n", if line % 3 == 0 { &long } else { "" }));
    chat.prints(task, &lines.collect::<String>());
  }
  let stage = stage_with(chat);
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let side = screen.desk.side.clone();
  opens(&mut screen, helpers(Some(2)));
  screen.awaits("This is thought number 60.");
  screen.scroll("lines-of-2", -700.0);
  screen.settle();
  let thoughts = screen.stands_in("lines-of-2");
  opens(&mut screen, tasks(Some(2)));
  screen.awaits("line 900");
  opens(&mut screen, tasks(Some(1)));
  screen.awaits("line 900");
  for _ in 0..10 {
    screen.scroll("output-of-task-1", -500.0);
    screen.settle();
  }
  let printed = screen.stands_in("output-of-task-1");
  assert!(!printed.is_empty() && !screen.shows("line 900"));

  screen.open(PARSER);
  screen.settle();
  stage.chat(CSV, |chat| {
    (1..=2).for_each(|task| chat.prints(task, "one more line\n"))
  });
  screen.desk.places.go(Place::Chat(CSV));
  assert_eq!(screen.stands_at_first_in("output-of-task-1"), printed);
  screen.settle();
  assert_eq!(screen.stands_in("output-of-task-1"), printed);
  side.open(tasks(Some(2)));
  screen.awaits("one more line");
  screen.settle();
  let end = screen.stands_in("output-of-task-2");
  assert!(end.iter().any(|(_, text)| text.contains("one more line")), "{end:?}");
  side.goes_to(helpers(Some(2)));
  screen.awaits_id("lines-of-2");
  screen.settle();
  assert_eq!(screen.stands_in("lines-of-2"), thoughts);
}

#[test]
fn helpers_keep_the_place_in_their_tab_and_not_in_the_chat() {
  let mut chat = with_helpers([(1, "tests", None), (2, "docs", None)]);
  chat.as_helper(2, |chat| {
    (1..=60).for_each(|number| chat.text(&format!("This is thought number {number}.")))
  });
  let mut world = scene::world_with(chat);
  let others = scene::with_many_others(&mut world);
  let stage = Stage::with(world);
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let side = screen.desk.side.clone();
  opens(&mut screen, helpers(Some(2)));
  screen.awaits("This is thought number 60.");
  screen.scroll("lines-of-2", -700.0);
  screen.settle();
  let before = screen.stands_in("lines-of-2");
  let is_at_end = before.iter().any(|(_, text)| text.contains("number 60."));
  assert!(!before.is_empty() && !is_at_end, "{before:?}");

  let identity = |screen: &Screen<'_>| screen.desk.known.shown().get_untracked().identity;
  let was = identity(&screen);
  for id in others {
    screen.open(id);
  }
  screen.open(CSV);
  assert_ne!(identity(&screen), was, "the window has let go of it");
  screen.awaits_id("lines-of-2");
  screen.settle();
  assert_eq!(screen.stands_in("lines-of-2"), before);

  side.close(&helpers(None));
  screen.settle();
  opens(&mut screen, helpers(Some(2)));
  screen.awaits("This is thought number 60.");
}

#[test]
fn helpers_and_tasks_scroll_with_the_wheel_held_down() {
  let mut chat = with_helpers((1..=20).map(|number| (number, "tests", None)));
  chat.as_helper(1, |chat| {
    for number in 1..=60 {
      chat.uses(
        &format!("s{number}"),
        "search",
        json!({"pattern": "row"}),
        "src/error.rs",
      );
      chat.text(&format!("This is thought number {number}."));
    }
  });
  for number in 1..=40 {
    chat.runs(task(number, SERVER, TaskState::Running));
  }
  let printed: String = (1..=500).map(|line| format!("line {line}.\n")).collect();
  chat.prints(1, &printed);
  let stage = stage_with(chat);

  let mut screen = page(&stage, helpers(None));
  screen.click("more-pane-helper");
  screen.awaits("This is thought number 60.");
  screen.settle();
  let first = screen.bounds("pane-helper-1").y;
  screen.drag_wheel("pane-helper-3", (0.0, 60.0));
  assert!(screen.bounds("pane-helper-1").y < first);
  assert!(is_chosen(&mut screen, "pane-helper-1"));
  assert!(!screen.is_there("lines-of-1-end"));
  screen.drag_wheel("lines-of-1", (0.0, -100.0));
  assert!(screen.is_there("lines-of-1-end"));

  let mut screen = page(&stage, tasks(Some(1)));
  screen.click("more-pane-task");
  screen.awaits("line 500.");
  screen.settle();
  let first = screen.bounds("pane-task-1").y;
  screen.drag_wheel("pane-task-3", (0.0, 60.0));
  assert!(screen.bounds("pane-task-1").y < first && is_chosen(&mut screen, "pane-task-1"));
  assert!(screen.shows("line 500."));
  screen.drag_wheel("output-of-task-1", (0.0, -200.0));
  assert!(!screen.shows("line 500."));
}

#[test]
fn helpers_render_only_what_changed() {
  let mut chat = with_helpers([(1, "tests", None), (2, "review", None)]);
  chat.runs(task(3, SERVER, TaskState::Running));
  chat.prints(3, "Listening\n");
  let stage = stage_with(chat);
  let renders = |screen: &mut Screen, does: &dyn Fn(&mut Conversation), shown: &str| {
    let renders = screen.renders(|screen| {
      stage.chat(CSV, does);
      screen.awaits(shown);
    });
    ["Helpers", "Tasks", "ListView", "Line"].map(|name| {
      let of = |full: &&str| full.split('<').next() == Some(name);
      renders.iter().find(|(full, _)| of(full)).map_or(0, |(_, times)| *times)
    })
  };
  let mut screen = page(&stage, helpers(None));
  let writes = |chat: &mut Conversation| chat.as_helper(1, |chat| chat.text("I look at the parser."));
  assert_eq!(renders(&mut screen, &writes, "I look at the parser."), [0; 4]);
  let ends = |chat: &mut Conversation| chat.helps(2, HelperNews::Ended(Ended::Done));
  assert_eq!(renders(&mut screen, &ends, "done"), [1, 0, 1, 1]);

  let mut screen = page(&stage, tasks(None));
  screen.awaits("Listening");
  let prints = |chat: &mut Conversation| chat.prints(3, "GET /routes\n");
  assert_eq!(renders(&mut screen, &prints, "GET /routes"), [0; 4]);
}

#[test]
fn helpers_say_for_how_long_they_work() {
  let stage = stage_with(csv(Far::Delegated));
  let screen = page(&stage, helpers(None));
  assert_eq!(says(&screen, "pane-helper-1"), "tests · DeepSeek 48 s Stop");
  let stage = stage_with(csv(Far::Passed));
  let screen = page(&stage, helpers(None));
  assert_eq!(says(&screen, "pane-helper-1"), "tests · DeepSeek +22 done");
  let stage = stage_with(csv_server_runs());
  let mut screen = page(&stage, tasks(None));
  screen.awaits("Listening on http://localhost:8080");
  assert_eq!(says(&screen, "pane-task-2"), "Starts the server · Codex 3 min Stop");
}

#[test]
fn helpers_have_a_line_at_work_that_does_not_go_while_steps_come() {
  let stage = stage_with(csv(Far::Delegated));
  let mut screen = page(&stage, helpers(Some(1)));
  screen.awaits_id("at-work-1");
  screen.settle();
  screen.wait(SECOND);
  screen.settle();
  let high = screen.bounds("at-work-1").height;
  let goes_to = |after: u64, plays: &dyn Fn(&mut Conversation)| {
    stage.chat(CSV, |chat| {
      chat.at = scene::now() + after;
      chat.as_helper(1, |chat| plays(chat));
    });
  };
  goes_to(1000, &|chat| chat.gives("h3", "Made it."));
  for round in 0..8_u64 {
    let id = format!("read-{round}");
    goes_to(1000 + round * 700, &|chat| {
      chat.calls(&id, "read_file", json!({ "path": format!("{id}.rs") }));
    });
    screen.settle();
    screen.wait(Duration::from_millis(600));
    screen.settle();
    assert!(screen.text("at-work-1").contains(&id), "{}", screen.text("at-work-1"));
    assert_eq!(screen.bounds("at-work-1").height, high);
    goes_to(1600 + round * 700, &|chat| chat.gives(&id, "1"));
    screen.settle();
    assert_eq!(screen.bounds("at-work-1").height, high);
    screen.wait(Duration::from_millis(100));
  }
}
