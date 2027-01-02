use std::time::Duration;

use serde_json::Value;
use simpleharness::closing;
use simpleharness::place::{Pane, Place};
use simpleharness_link::approval::{Approval, Need};
use simpleharness_link::chat::{ChatId, Now, Outcome, Question};
use simpleharness_link::messages::Ask;
use simpleharness_link::task::{Task, TaskState};
use simpleharness_link::terminal::{Input, Runs, Shell, Types, Wish};
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Step, ToolCall};
use simpleharness_ui::keys::IS_A_MAC;
use simpleharness_ui::presses::{DOUBLE, TO_SEE_IT};

use crate::browser::{presses_beside_the_controls_of, puts_the_pane_away, waits_for_approval};
use crate::closing::plans;
use crate::panes::change as change_of_file;
use crate::support::conversation::{Conversation, who};
use crate::support::keeper::{MINI, connected};
use crate::support::scene::{self, CSV, FERRY_TIMES, HEIC, PARSER, csv_server_runs, stands};
use crate::support::screen::Screen;
use crate::support::stage::Stage;
use crate::support::terminals::{self, runs};
use crate::support::window::Window;
use crate::support::world::World;

const TEXT: &str = "message-text";
const SCREEN: &str = "terminal-screen";
const SERVER: &str = "cargo run -- harbour.csv";

fn world() -> World {
  let mut world = scene::world_with(csv_server_runs());
  world.terminals.are_possible = true;
  world
}

fn stage() -> Stage {
  Stage::with(world())
}

fn screen_on(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.desk.side.widen(520.0, true);
  screen.open(CSV);
  screen.settle();
  screen
}

fn adds(screen: &mut Screen<'_>, what: &str) {
  screen.click("add-to-panes");
  screen.settle();
  screen.wait(TO_SEE_IT);
  screen.click(&format!("add-{what}"));
  screen.settle();
}

fn opens_it(screen: &mut Screen<'_>) {
  screen.desk.side.bring_back();
  screen.settle();
  screen.wait(TO_SEE_IT);
  screen.click("choice-terminal");
  screen.awaits_id(SCREEN);
  screen.awaits("PS>");
}

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = screen_on(stage);
  opens_it(&mut screen);
  screen
}

fn change<T>(stage: &Stage, change: impl FnOnce(&mut terminals::Terminals) -> T) -> T {
  stage.change(|world| change(&mut world.terminals))
}

fn task_of(stage: &Stage, number: u32) -> Pane {
  let begun = stage.world(|world| {
    let tasks = &world.chat(CSV).unwrap().tasks;
    tasks.iter().find(|task| task.id == number).map(|task| task.begun)
  });
  Pane::of_task(number, Some(begun.expect("it is listed")))
}

fn something_runs(stage: &Stage) {
  let now = stage.clock.now();
  change(stage, |terminals| terminals.is(CSV, Shell::Works(runs(SERVER, now))));
}

fn is_there(stage: &Stage, chat: ChatId) -> bool {
  stage.world(|world| world.terminals.of(chat).is_some())
}

fn typed(stage: &Stage) -> Vec<Input> {
  stage.world(|world| {
    world
      .terminals
      .of(CSV)
      .map(|open| open.typed.clone())
      .unwrap_or_default()
  })
}

fn wishes(stage: &Stage, which: impl Fn(&Wish) -> bool) -> usize {
  let is_one = |ask: &Ask| matches!(ask, Ask::Terminal { wish, .. } if which(wish)).then_some(());
  stage.asked(is_one).len()
}

fn answers(stage: &Stage) -> usize {
  stage.asked(|ask| matches!(ask, Ask::Answer { .. }).then_some(())).len()
}

fn shown(screen: &Screen<'_>) -> Option<Pane> {
  screen.desk.side.opened().get_untracked().shown().cloned()
}

fn has_tab(screen: &Screen<'_>) -> bool {
  let opened = screen.desk.side.opened().get_untracked();
  opened.tabs.contains(&Pane::Terminal)
}

fn presses_the_cross(screen: &mut Screen<'_>) {
  screen.click("close-terminal");
  screen.settle();
}

#[test]
fn terminal_opens_from_the_plus_and_from_the_empty_pane_and_has_one_tab() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  screen.desk.side.bring_back();
  screen.settle();
  assert_eq!(screen.ids("choice-")[..2], ["choice-terminal", "choice-changes"]);
  opens_it(&mut screen);
  assert_eq!(shown(&screen), Some(Pane::Terminal));
  assert_eq!(screen.focus().as_deref(), Some(SCREEN));
  assert!(screen.shows(FERRY_TIMES));
  screen.picture("terminal-tab");
  screen.key("l");
  screen.until("it is typed", |_| typed(&stage) == [Input::Typed("l".into())]);

  adds(&mut screen, "changes");
  adds(&mut screen, "terminal");
  assert_eq!(shown(&screen), Some(Pane::Terminal));
  assert_eq!(screen.ids("tab-"), ["tab-terminal", "tab-changes"]);
  assert_eq!(wishes(&stage, |wish| matches!(wish, Wish::Open(_))), 1);
}

#[test]
fn terminal_is_not_offered_where_the_runner_has_none() {
  let stage = stage();
  change(&stage, |terminals| terminals.are_possible = false);
  let mut screen = screen_on(&stage);
  screen.desk.side.bring_back();
  screen.settle();
  assert!(!screen.is_there("choice-terminal") && screen.is_there("choice-browser"));
}

#[test]
fn terminal_is_as_it_was_after_another_tab_another_chat_and_a_pane_put_away() {
  let stage = stage();
  let mut screen = opened(&stage);
  let lines: Vec<_> = (0..200).map(|line| format!("line {line} of the build")).collect();
  let lines: Vec<_> = lines.iter().map(String::as_str).collect();
  change(&stage, |terminals| terminals.prints(CSV, &lines));
  screen.awaits("line 199 of");
  screen.turn_wheel(SCREEN, -2000.0);
  screen.until("it has scrolled", |screen| !screen.shows("line 199 of"));
  screen.settle();
  let before = screen.text(SCREEN);

  let is_as_it_was = |screen: &mut Screen<'_>| {
    screen.settle();
    assert_eq!(
      (shown(screen), screen.text(SCREEN)),
      (Some(Pane::Terminal), before.clone())
    );
  };
  adds(&mut screen, "changes");
  assert!(!screen.is_there(SCREEN));
  screen.click("tab-terminal");
  is_as_it_was(&mut screen);
  puts_the_pane_away(&mut screen);
  screen.desk.side.bring_back();
  is_as_it_was(&mut screen);
  screen.open(HEIC);
  screen.settle();
  assert!(!has_tab(&screen));
  screen.open(CSV);
  is_as_it_was(&mut screen);
  assert_eq!(wishes(&stage, |wish| matches!(wish, Wish::Close { .. })), 0);
}

#[test]
fn terminal_in_which_nothing_runs_ends_with_its_tab() {
  let stage = stage();
  let mut screen = opened(&stage);
  presses_the_cross(&mut screen);
  screen.until("its tab is gone", |screen| !has_tab(screen));
  screen.settle();
  assert!(!is_there(&stage, CSV));
  assert_eq!(screen.focus().as_deref(), Some(TEXT));
}

#[test]
fn terminal_asks_before_it_ends_what_runs() {
  let stage = stage();
  let mut screen = opened(&stage);
  something_runs(&stage);
  adds(&mut screen, "changes");
  presses_the_cross(&mut screen);
  screen.awaits_id("terminal-closing");
  assert_eq!(shown(&screen), Some(Pane::Terminal), "one sees what is asked about");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("terminal-close-to-background"));
  screen.picture("terminal-closes-while-it-runs");

  screen.click("terminal-keep-open");
  screen.settle();
  assert!(!screen.is_there("terminal-closing") && is_there(&stage, CSV));
  assert_eq!(screen.focus().as_deref(), Some(SCREEN));

  presses_the_cross(&mut screen);
  screen.awaits_id("terminal-closing");
  screen.click("tab-changes");
  screen.settle();
  screen.click("tab-terminal");
  screen.settle();
  assert!(
    !screen.is_there("terminal-closing"),
    "whoever turns away does not close it"
  );

  presses_the_cross(&mut screen);
  screen.awaits_id("terminal-closing");
  screen.click("terminal-close-and-end");
  screen.until("its tab is gone", |screen| !has_tab(screen));
  assert!(!is_there(&stage, CSV));
}

#[test]
fn terminal_question_goes_with_esc_after_a_second_press_on_the_cross() {
  let stage = stage();
  let mut screen = opened(&stage);
  something_runs(&stage);
  presses_the_cross(&mut screen);
  screen.awaits_id("terminal-closing");
  screen.click("message-text");
  screen.key("Esc");
  screen.settle();
  assert!(screen.is_there("terminal-closing"), "that is none for the pane");
  presses_the_cross(&mut screen);
  screen.begins_to_write_in("close-terminal");
  assert_eq!(screen.focus().as_deref(), Some("close-terminal"));
  screen.key("Esc");
  screen.settle();
  assert!(!screen.is_there("terminal-closing") && is_there(&stage, CSV));
  assert_eq!(screen.focus().as_deref(), Some(SCREEN));
  assert_eq!(typed(&stage), []);
}

#[test]
fn terminal_question_keeps_the_keys_after_a_press_beside_every_control() {
  let stage = stage();
  let mut screen = opened(&stage);
  something_runs(&stage);
  presses_the_cross(&mut screen);
  screen.awaits_id("terminal-closing");
  for beside in ["terminal-above", "tabs-of-panes"] {
    for before in ["terminal-close-to-background", TEXT] {
      for (key, to) in [("Tab", "terminal-keep-open"), ("Shift+Tab", "terminal-close-and-end")] {
        screen.begins_to_write_in(before);
        presses_beside_the_controls_of(&mut screen, beside);
        screen.key(key);
        screen.settle();
        assert_eq!(
          screen.focus().as_deref(),
          Some(to),
          "{key} after {beside}, from {before}"
        );
      }
      screen.begins_to_write_in(before);
      presses_beside_the_controls_of(&mut screen, beside);
      screen.key("Esc");
      screen.settle();
      assert!(!screen.is_there("terminal-closing"), "{beside}, from {before}");
      assert!(is_there(&stage, CSV));
      assert_eq!(screen.focus().as_deref(), Some(SCREEN));
      presses_the_cross(&mut screen);
      screen.awaits_id("terminal-closing");
    }
  }
  assert_eq!(typed(&stage), []);
}

#[test]
fn terminal_is_asked_to_close_only_once_while_the_question_is_open() {
  let stage = stage();
  let mut screen = opened(&stage);
  something_runs(&stage);
  let is_close = |wish: &Wish| matches!(wish, Wish::Close { .. });
  let asks_to_close = move |ask: &Ask| matches!(ask, Ask::Terminal { wish, .. } if is_close(wish));
  let held = stage.holds_replies(asks_to_close);
  presses_the_cross(&mut screen);
  presses_the_cross(&mut screen);
  screen.until("it is asked", |_| wishes(&stage, is_close) == 1);
  assert!(!screen.is_there("terminal-closing"));
  held.go();
  screen.awaits_id("terminal-closing");

  let held = stage.holds_replies(asks_to_close);
  screen.click(TEXT);
  presses_the_cross(&mut screen);
  assert_eq!(screen.focus().as_deref(), Some("terminal-close-to-background"));
  screen.key("Esc");
  screen.settle();
  assert!(!screen.is_there("terminal-closing"));
  held.go();
  screen.wait(Duration::from_secs(1));
  screen.settle();
  assert!(!screen.is_there("terminal-closing") && is_there(&stage, CSV));
  assert_eq!(wishes(&stage, is_close), 1);

  presses_the_cross(&mut screen);
  screen.awaits_id("terminal-closing");
  assert_eq!(wishes(&stage, is_close), 2);
}

#[test]
fn terminal_question_goes_when_what_ran_is_over() {
  let stage = stage();
  let mut screen = opened(&stage);
  something_runs(&stage);
  presses_the_cross(&mut screen);
  screen.awaits_id("terminal-closing");
  change(&stage, |terminals| terminals.is(CSV, Shell::Works(Runs::Nothing)));
  screen.until("nobody is asked", |screen| !screen.is_there("terminal-closing"));
  screen.settle();
  assert!(has_tab(&screen));
  assert_eq!(screen.focus().as_deref(), Some(TEXT));
}

#[test]
fn terminal_goes_to_the_background_by_its_button_and_begins_anew() {
  let stage = stage();
  let mut screen = opened(&stage);
  something_runs(&stage);
  screen.settle();
  assert!(!screen.is_there("terminal-to-background"));
  screen.wait(Duration::from_secs(2));
  screen.awaits_id("terminal-to-background");
  screen.click("terminal-to-background");
  screen.awaits_id("tab-tasks");
  screen.settle();
  assert_eq!(shown(&screen), Some(Pane::Terminal));
  assert_eq!(screen.dot("tab-tasks").as_deref(), Some("New"));
  screen.picture("terminal-with-a-new-task-behind");
  assert!(is_there(&stage, CSV) && stage.world(|world| world.terminals.in_background()) == 1);

  screen.click("tab-tasks");
  screen.settle();
  assert_eq!(screen.dot("tab-tasks"), None);
  screen.wait(TO_SEE_IT);
  screen.click("tab-terminal");
  screen.settle();
  assert_eq!(screen.dot("tab-tasks"), None, "one has seen it");
}

#[test]
fn terminal_goes_to_the_background_by_its_question_and_comes_back() {
  let stage = stage();
  let mut screen = opened(&stage);
  something_runs(&stage);
  change(&stage, |terminals| terminals.prints(CSV, &["48 of 128 rows"]));
  presses_the_cross(&mut screen);
  screen.awaits_id("terminal-closing");
  screen.click("terminal-close-to-background");
  screen.until("its tab is gone", |screen| !has_tab(screen));
  assert_eq!(shown(&screen), Some(task_of(&stage, 3)));
  assert!(!is_there(&stage, CSV));
  screen.awaits("48 of 128 rows");
  let ids = screen.ids("pane-task-");
  let says = |id: &str| screen.text(&format!("pane-task-{id}"));
  assert!(says("3").contains(SERVER) && says("3").contains("You"), "{ids:?}");
  assert!(says("2").contains("Codex"));
  screen.picture("terminal-in-background");

  screen.click("terminal-of-task-button");
  screen.awaits_id(SCREEN);
  screen.awaits("48 of 128 rows");
  screen.settle();
  assert_eq!(shown(&screen), Some(Pane::Terminal));
  assert_eq!(screen.focus().as_deref(), Some(SCREEN));
  assert_eq!(stage.world(|world| world.terminals.in_background()), 0);
}

#[test]
fn terminal_that_goes_to_the_background_is_chosen_there_also_if_its_row_comes_later() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  screen.desk.side.open(task_of(&stage, 2));
  screen.awaits_id("output-of-task-2");
  adds(&mut screen, "terminal");
  screen.awaits_id(SCREEN);
  something_runs(&stage);
  presses_the_cross(&mut screen);
  screen.awaits_id("terminal-closing");
  let news = stage.holds_news();
  screen.click("terminal-close-to-background");
  screen.until("its tab is gone", |screen| !has_tab(screen));
  screen.settle();
  screen.click("tab-tasks");
  screen.settle();
  assert!(!screen.is_there("pane-task-3"));
  news.go();
  screen.awaits_id("output-of-task-3");
  assert_eq!(screen.said("pane-task-3", "a11y_selected").as_deref(), Some("true"));
}

fn goes_to_the_terminal(stage: &Stage, screen: &mut Screen<'_>, command: &str) {
  screen.awaits_id("terminal-of-task-button");
  screen.click("terminal-of-task-button");
  screen.until("the other one is there", |_| {
    let shell = stage.world(|world| world.terminals.of(CSV).map(|open| open.terminal.shell.clone()));
    shell.is_some_and(|shell| matches!(shell, Shell::Works(Runs::Programs(runs)) if runs.command == command))
  });
  screen.settle();
}

fn shows_only(screen: &mut Screen<'_>, task: u32, output: &str, gone: &str) {
  screen.awaits(output);
  screen.settle();
  assert!(!screen.shows(gone), "{gone}");
  let row = format!("pane-task-{task}");
  assert_eq!(screen.said(&row, "a11y_selected").as_deref(), Some("true"), "{row}");
  assert!(screen.is_there("terminal-of-task"));
}

#[test]
fn terminal_changes_places_with_a_task_and_a_task_that_is_over_has_no_strip() {
  let stage = stage();
  let mut screen = opened(&stage);
  something_runs(&stage);
  screen.wait(Duration::from_secs(2));
  screen.awaits_id("terminal-to-background");
  screen.click("terminal-to-background");
  screen.awaits_id("tab-tasks");
  let now = stage.clock.now();
  change(&stage, |terminals| {
    terminals.is(CSV, Shell::Works(runs("vim notes.md", now)));
  });
  screen.click("tab-tasks");
  screen.settle();
  screen.desk.side.open(task_of(&stage, 3));
  goes_to_the_terminal(&stage, &mut screen, SERVER);
  assert_eq!(shown(&screen), Some(Pane::Terminal));

  let task = stage.world(|world| world.chat(CSV).unwrap().tasks.last().unwrap().clone());
  assert_eq!(task.command, "vim notes.md");
  screen.desk.side.open(task_of(&stage, task.id));
  screen.awaits_id("terminal-of-task");
  stage.chat(CSV, |chat| chat.is_over(task.id, 0));
  screen.until("the strip is gone", |screen| !screen.is_there("terminal-of-task"));
  screen.desk.side.open(task_of(&stage, 2));
  screen.settle();
  assert!(!screen.is_there("terminal-of-task"), "an agent has started it");
}

#[test]
fn terminal_that_changes_places_leaves_nothing_of_the_task_that_went_into_it() {
  const VIM: &str = "vim notes.md";
  let stage = with_nothing_else_running();
  let mut screen = opened(&stage);
  something_runs(&stage);
  change(&stage, |terminals| terminals.prints(CSV, &["48 of 128 rows"]));
  screen.wait(Duration::from_secs(2));
  screen.awaits_id("terminal-to-background");
  screen.click("terminal-to-background");
  screen.awaits_id("tab-tasks");
  let now = stage.clock.now();
  change(&stage, |terminals| {
    terminals.is(CSV, Shell::Works(runs(VIM, now)));
    terminals.prints(CSV, &["a note in vim"]);
  });
  let server = (SERVER, "48 of 128 rows");
  let vim = (VIM, "a note in vim");
  screen.click("tab-tasks");
  shows_only(&mut screen, 1, server.1, vim.1);
  // The first one was named to the pane, the second one only stood first.
  for (task, goes, comes) in [(2, server, vim), (3, vim, server)] {
    goes_to_the_terminal(&stage, &mut screen, goes.0);
    screen.wait(TO_SEE_IT);
    screen.click("tab-tasks");
    shows_only(&mut screen, task, comes.1, goes.1);
  }
  screen.open(HEIC);
  screen.settle();
  screen.open(CSV);
  shows_only(&mut screen, 3, server.1, vim.1);

  change(&stage, |terminals| terminals.is(CSV, Shell::Works(Runs::Nothing)));
  goes_to_the_terminal(&stage, &mut screen, SERVER);
  screen.wait(TO_SEE_IT);
  screen.click("tab-tasks");
  screen.settle();
  assert!(!screen.shows(server.1) && screen.ids("pane-task-").is_empty());
}

#[test]
fn terminal_that_takes_the_only_task_back_from_another_window_leaves_nothing_of_it() {
  let mut world = world();
  let others = scene::with_many_others(&mut world);
  let chat = world.chat_mut(CSV).unwrap();
  let task = Task {
    from_terminal: true,
    background: true,
    state: TaskState::Running,
    ..chat.tasks[0].clone()
  };
  chat.tasks.clear();
  chat.runs(Task { id: 1, ..task });
  chat.prints(1, "48 of 128 rows\n");
  let stage = Stage::with(world);
  let mut screen = screen_on(&stage);
  screen.desk.side.open(task_of(&stage, 1));
  screen.awaits("48 of 128 rows");
  let was = screen.desk.known.shown().get_untracked().identity;
  for other in others {
    screen.open(other);
  }
  stage.chat(CSV, |chat| chat.tasks.clear());
  screen.open(CSV);
  let is = screen.desk.known.shown().get_untracked().identity;
  assert_ne!(is, was, "the window has let go of it");
  screen.awaits("Nothing runs in the background");
  assert!(!screen.shows("48 of 128 rows"));
  assert_eq!(shown(&screen), Some(Pane::TASKS));
}

#[test]
fn terminal_keeps_its_keys_from_what_the_chat_asks() {
  let stage = stage();
  let mut screen = opened(&stage);
  waits_for_approval(&stage, &mut screen);
  for key in ["a", "Enter", "Ctrl+Enter", "Esc"] {
    screen.key(key);
  }
  screen.settle();
  assert_eq!((answers(&stage), screen.focus().as_deref()), (0, Some(SCREEN)));
  // ⌘↩ of a Mac is nothing to a shell.
  assert_eq!(typed(&stage).len(), if IS_A_MAC { 3 } else { 4 });

  change(&stage, |terminals| terminals.goes(CSV));
  screen.until("its tab is gone", |screen| !has_tab(screen));
  for key in ["Enter", "Ctrl+Enter"] {
    screen.key(key);
  }
  screen.settle();
  assert_eq!(answers(&stage), 0, "they were meant for the terminal");
}

#[test]
fn terminal_hands_the_keyboard_over_with_f6() {
  let stage = stage();
  let mut screen = opened(&stage);
  screen.key("F6");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some(TEXT));
  screen.key("F6");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some(SCREEN));
  assert!(typed(&stage).is_empty());
}

#[test]
fn terminal_stays_in_front_while_one_writes_in_it() {
  for is_written_in in [true, false] {
    let stage = stage();
    let mut screen = opened(&stage);
    if !is_written_in {
      screen.click(TEXT);
      screen.settle();
    }
    stage.chat(CSV, proposes_a_change);
    screen.awaits_id("tab-proposed");
    screen.settle();
    assert_eq!(shown(&screen) == Some(Pane::Terminal), is_written_in);
    let dot = screen.dot("tab-proposed");
    assert_eq!(dot.as_deref(), is_written_in.then_some("Needs you"));
    let expected = if is_written_in { SCREEN } else { TEXT };
    assert_eq!(screen.focus().as_deref(), Some(expected));
  }
}

fn proposes_a_change(chat: &mut Conversation) {
  let approval = Approval {
    call: ToolCall {
      id: "p1".to_owned(),
      tool: "apply_patch".to_owned(),
      arguments: Value::Null,
    },
    needs: vec![Need::Change {
      path: "src/main.rs".to_owned(),
      outside: false,
      special: None,
    }],
    changes: vec![change_of_file("src/main.rs", Some("one\n"), Some("two\n"))],
    offers: Vec::new(),
  };
  chat.step(Step::ToolCall(approval.call.clone()));
  chat.asks(who("Codex"), Question::Approval(approval));
}

#[test]
fn terminal_says_why_it_is_over_and_starts_again() {
  let stage = stage();
  let mut screen = opened(&stage);
  let told = Told::said("There is no PowerShell.");
  for (shell, says) in [
    (Shell::Ended(Some(1)), "with code 1"),
    (Shell::FolderGone, "The folder is gone"),
    (Shell::NotStarted(told), "The shell did not start"),
  ] {
    change(&stage, |terminals| terminals.is(CSV, shell));
    screen.awaits(says);
    screen.click("terminal-strip-button");
    screen.until("it works", |screen| !screen.shows(says));
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some(SCREEN));
  }
}

#[test]
fn terminal_shows_why_the_runner_refuses_one() {
  let stage = stage();
  stage.refuses(|ask| matches!(ask, Ask::Terminal { .. }), "The chat is being deleted.");
  let mut screen = screen_on(&stage);
  screen.desk.side.bring_back();
  screen.settle();
  screen.wait(TO_SEE_IT);
  screen.click("choice-terminal");
  screen.awaits("The chat is being deleted.");
  stage.obeys();
  screen.click("terminal-strip-button");
  screen.awaits("PS>");
}

#[test]
fn terminal_is_gone_with_its_runner_and_its_window() {
  let stage = stage();
  let mut screen = opened(&stage);
  screen.until("the tab is remembered", |screen| {
    screen.wait(Duration::from_secs(1));
    stage.world(|world| {
      world
        .remembered
        .as_ref()
        .is_some_and(|kept| kept.to_string().contains("Terminal"))
    })
  });
  let kept = stage.world(|world| world.remembered.clone());
  stage.crash();
  screen.until("its tab is gone", |screen| !has_tab(screen));
  drop(screen);

  stage.change(|world| world.remembered = kept);
  let screen = screen_on(&stage);
  assert!(!has_tab(&screen) && !screen.desk.side.opened().get_untracked().is_open);
}

#[test]
fn terminal_lives_on_when_only_the_line_is_cut() {
  let stage = stage();
  let mut screen = opened(&stage);
  stage.cut();
  change(&stage, |terminals| terminals.prints(CSV, &["said meanwhile"]));
  screen.awaits("said meanwhile");
  assert!(has_tab(&screen));
  screen.key("x");
  screen.until("it is typed", |_| typed(&stage) == [Input::Typed("x".into())]);
}

#[test]
fn terminal_of_another_computer_is_that_of_its_runner() {
  let here = stage();
  here.keeper.change(|stands| {
    *stands = connected();
    stands.devices.retain(|device| device.id == MINI);
  });
  let there = Stage::beside(&here, "Mini PC", world());
  let (mut screen, computers) = Screen::with_others(&here, &[(MINI, &there)]);
  let other = computers.others().get_untracked()[0].clone();
  other.side.widen(520.0, true);
  other.places.go(Place::Chat(CSV));
  screen.settle();
  other.side.bring_back();
  screen.settle();
  screen.wait(TO_SEE_IT);
  screen.click("choice-terminal");
  screen.awaits("PS>");
  screen.key("x");
  screen.until("it is typed", |_| typed(&there) == [Input::Typed("x".into())]);
  assert!(!is_there(&here, CSV));
}

#[test]
fn terminal_begins_a_new_chat_and_leaves_what_is_written() {
  let stage = stage();
  let mut screen = Screen::on(&stage);
  screen.desk.new_chat();
  screen.settle();
  screen.click(TEXT);
  screen.write("Look at the build");
  opens_it(&mut screen);
  let chat = screen.desk.known.shown().get_untracked().number.get_untracked();
  assert!(is_there(&stage, chat.expect("it has begun")));
  assert_eq!(screen.value(TEXT), "Look at the build");
}

fn with_nothing_else_running() -> Stage {
  let stage = stage();
  stage.change(|world| {
    for chat in [CSV, PARSER] {
      let chat = world.chat_mut(chat).unwrap();
      chat.tasks.clear();
      stands(chat, Now::Idle, Some(Outcome::Done));
    }
  });
  stage
}

fn opened_in<'s>(stage: &'s Stage, window: &Window) -> Screen<'s> {
  let mut screen = Screen::with(stage, window.handle());
  screen.desk.side.widen(520.0, true);
  screen.open(CSV);
  opens_it(&mut screen);
  window.asked();
  screen
}

fn goes_on(stage: &Stage) -> usize {
  stage.asked(|ask| matches!(ask, Ask::KeepWorking).then_some(())).len()
}

fn is_open(ask: &Ask) -> bool {
  matches!(
    ask,
    Ask::Terminal {
      wish: Wish::Open(_),
      ..
    }
  )
}

fn is_move(ask: &Ask) -> bool {
  matches!(
    ask,
    Ask::Terminal {
      wish: Wish::ToBackground { .. },
      ..
    }
  )
}

fn is_close(ask: &Ask) -> bool {
  matches!(
    ask,
    Ask::Terminal {
      wish: Wish::Close { .. },
      ..
    }
  )
}

#[test]
fn terminal_at_rest_ends_with_the_window_though_the_runner_goes_on() {
  let (stage, window) = (with_nothing_else_running(), Window::new());
  stage.chat(HEIC, |chat| {
    plans(chat, "2026-03-13 09:00", None);
  });
  let mut screen = opened_in(&stage, &window);
  closing::ask(&screen.desk);
  closing::ask(&screen.desk);
  screen.until("it is closed", |_| window.asked() == 1);
  assert!(!screen.is_there("closing") && !is_there(&stage, CSV));
  drop(screen);

  let mut screen = screen_on(&stage);
  assert!(!has_tab(&screen));
  opens_it(&mut screen);
  assert_eq!(wishes(&stage, |wish| matches!(wish, Wish::Open(_))), 2);
}

#[test]
fn terminal_is_counted_before_the_window_closes_also_if_the_news_of_it_are_late() {
  let (stage, window) = (with_nothing_else_running(), Window::new());
  let mut screen = opened_in(&stage, &window);
  let news = stage.holds_news();
  something_runs(&stage);
  closing::ask(&screen.desk);
  screen.awaits_id("closing");
  let asks = screen.text("closing");
  assert!(asks.contains("1 command"), "{asks}");
  window.asked();
  drop(news);
  screen.click("closing-stop");
  screen.until("it is closed", |_| window.asked() == 1);
  assert!(!is_there(&stage, CSV));
}

#[test]
fn terminal_is_waited_for_if_the_window_closes_while_it_opens() {
  let (stage, window) = (with_nothing_else_running(), Window::new());
  let mut screen = Screen::with(&stage, window.handle());
  screen.desk.side.widen(520.0, true);
  screen.open(CSV);
  let held = stage.holds(|ask| matches!(ask, Ask::Terminal { .. }));
  screen.desk.side.bring_back();
  screen.settle();
  screen.wait(TO_SEE_IT);
  screen.click("choice-terminal");
  screen.awaits_id(SCREEN);
  window.asked();
  closing::ask(&screen.desk);
  screen.settle();
  assert_eq!(window.asked(), 0);
  held.go();
  screen.until("it is closed", |_| window.asked() == 1);
  assert!(!is_there(&stage, CSV));
}

fn is_still_closed_by_the_next_press(screen: &mut Screen<'_>, window: &Window) {
  window.asked();
  closing::ask(&screen.desk);
  screen.until("it is closed", |_| window.asked() == 1);
}

#[test]
fn terminal_that_never_opens_keeps_the_window_open_and_says_why() {
  let (stage, window) = (with_nothing_else_running(), Window::new());
  let mut screen = Screen::with(&stage, window.handle());
  screen.desk.side.widen(520.0, true);
  screen.open(CSV);
  let held = stage.holds(is_open);
  screen.desk.side.bring_back();
  screen.settle();
  screen.wait(TO_SEE_IT);
  screen.click("choice-terminal");
  screen.awaits_id(SCREEN);
  for (way, says) in [
    ("", "A terminal is not ready yet"),
    ("closing-stop", "A terminal is not ready yet"),
    ("closing-keep", "has not answered for 5 seconds"),
  ] {
    match way {
      "" => closing::ask(&screen.desk),
      button => screen.click(button),
    }
    screen.settle();
    assert!(!screen.shows(says), "{way}");
    screen.wait(Duration::from_secs(6));
    screen.awaits(says);
    assert!(screen.is_there("closing"), "{way}");
  }
  held.go();
  screen.awaits("PS>");
  is_still_closed_by_the_next_press(&mut screen, &window);
  assert!(!is_there(&stage, CSV));
}

#[test]
fn terminal_that_begins_anew_is_waited_for_if_the_window_closes() {
  let (stage, window) = (with_nothing_else_running(), Window::new());
  let mut screen = opened_in(&stage, &window);
  something_runs(&stage);
  screen.wait(Duration::from_secs(3));
  screen.awaits_id("terminal-to-background");
  let held = stage.holds_replies(is_move);
  let news = stage.holds_news();
  screen.click("terminal-to-background");
  screen.settle();
  closing::ask(&screen.desk);
  screen.awaits_id("closing");
  window.asked();
  screen.click("closing-stop");
  screen.settle();
  assert_eq!(window.asked(), 0);
  held.go();
  screen.until("it is closed", |_| window.asked() == 1);
  assert!(!is_there(&stage, CSV));
  drop(news);
}

#[test]
fn terminal_at_rest_that_does_not_end_keeps_the_window_open_and_says_why() {
  let (stage, window) = (with_nothing_else_running(), Window::new());
  let mut screen = opened_in(&stage, &window);
  stage.refuses(is_close, "The shell does not end.");
  closing::ask(&screen.desk);
  screen.awaits("The shell does not end.");
  assert!(screen.is_there("closing") && is_there(&stage, CSV));
  stage.obeys();

  let held = stage.holds(is_close);
  closing::ask(&screen.desk);
  screen.settle();
  screen.wait(Duration::from_secs(6));
  screen.awaits("A terminal has not ended yet");
  held.go();
  is_still_closed_by_the_next_press(&mut screen, &window);
  assert!(!is_there(&stage, CSV));
}

#[test]
fn terminal_that_cannot_become_a_task_keeps_the_window_open_and_says_why() {
  let (stage, window) = (with_nothing_else_running(), Window::new());
  let mut screen = opened_in(&stage, &window);
  something_runs(&stage);
  screen.settle();
  closing::ask(&screen.desk);
  screen.awaits_id("closing");
  window.asked();
  stage.refuses(is_move, "There is no place for its output.");
  screen.click("closing-keep");
  screen.awaits("There is no place for its output.");
  assert_eq!((window.asked(), is_there(&stage, CSV)), (0, true));
  stage.obeys();
  screen.click("closing-keep");
  screen.until("it is closed", |_| window.asked() == 1);
  assert!(!is_there(&stage, CSV));
}

#[test]
fn terminal_that_cannot_become_a_task_is_named_at_once_if_another_chat_does_not_answer() {
  for (hangs, refuses) in [(CSV, HEIC), (HEIC, CSV)] {
    let (stage, window) = (with_nothing_else_running(), Window::new());
    let mut screen = opened_in(&stage, &window);
    screen.open(HEIC);
    opens_it(&mut screen);
    let now = stage.clock.now();
    change(&stage, |terminals| {
      for chat in [CSV, HEIC] {
        terminals.is(chat, Shell::Works(runs(SERVER, now)));
      }
    });
    screen.settle();
    closing::ask(&screen.desk);
    screen.awaits_id("closing");
    window.asked();
    let is_of =
      |wanted: ChatId| move |ask: &Ask| is_move(ask) && matches!(ask, Ask::Terminal { chat, .. } if *chat == wanted);
    let _hangs = stage.holds(is_of(hangs));
    stage.refuses(is_of(refuses), "There is no place for its output.");
    screen.click("closing-keep");
    screen.awaits("There is no place for its output.");
    screen.wait(Duration::from_secs(6));
    screen.settle();
    assert!(screen.shows("There is no place for its output."));
    assert_eq!(window.asked(), 0);
  }
}

#[test]
fn terminal_of_a_runner_that_hangs_keeps_the_window_open_only_until_the_second_press() {
  let (stage, window) = (with_nothing_else_running(), Window::new());
  let mut screen = opened_in(&stage, &window);
  something_runs(&stage);
  screen.settle();
  closing::ask(&screen.desk);
  screen.awaits_id("closing");
  window.asked();
  let _hangs = stage.holds(|_| true);
  for press_after_stop in [false, true] {
    if press_after_stop {
      screen.click("closing-stop");
      screen.settle();
      screen.key("Esc");
      screen.settle();
      closing::ask(&screen.desk);
      screen.awaits_id("closing");
      window.asked();
      screen.wait(DOUBLE);
    }
    screen.click("closing-keep");
    screen.settle();
    assert!(!screen.shows("has not answered"));
    screen.wait(Duration::from_secs(6));
    screen.awaits("has not answered for 5 seconds");
    assert!(window.asked() == 0 && screen.is_there("closing"));
  }
  screen.picture("closing-without-an-answer");
  screen.click("closing-keep");
  assert_eq!(window.asked(), 1);
}

#[test]
fn terminal_that_is_slow_to_end_leaves_the_window_open_after_esc() {
  let (stage, window) = (with_nothing_else_running(), Window::new());
  let mut screen = opened_in(&stage, &window);
  something_runs(&stage);
  screen.settle();
  closing::ask(&screen.desk);
  screen.awaits_id("closing");
  window.asked();
  let held = stage.holds_replies(is_close);
  screen.click("closing-stop");
  screen.until("its tab is gone", |screen| !has_tab(screen));
  screen.until("it is to end", |_| {
    stage.asked(|ask| is_close(ask).then_some(())).len() == 1
  });
  screen.key("Esc");
  screen.settle();
  held.go();
  screen.until("all goes on", |_| goes_on(&stage) == 1);
  assert_eq!((window.asked(), screen.focus().as_deref()), (0, Some(TEXT)));
}

#[test]
fn terminal_that_does_not_end_keeps_the_window_open_and_says_why() {
  let (stage, window) = (with_nothing_else_running(), Window::new());
  let mut screen = opened_in(&stage, &window);
  something_runs(&stage);
  screen.settle();
  closing::ask(&screen.desk);
  screen.awaits_id("closing");
  window.asked();
  stage.refuses(is_close, "The server does not end.");
  screen.click("closing-stop");
  screen.awaits("The server does not end.");
  screen.until("all goes on", |_| goes_on(&stage) == 1);
  assert_eq!(window.asked(), 0);
  stage.obeys();
  screen.click("closing-stop");
  screen.until("it is closed", |_| window.asked() == 1);
  assert!(!is_there(&stage, CSV));
}

#[test]
fn terminal_becomes_a_task_if_all_is_to_go_on_without_the_window() {
  let (stage, window) = (with_nothing_else_running(), Window::new());
  let mut screen = opened_in(&stage, &window);
  something_runs(&stage);
  screen.settle();
  closing::ask(&screen.desk);
  screen.awaits_id("closing");
  window.asked();
  screen.click("closing-keep");
  screen.until("it is closed", |_| window.asked() == 1);
  let in_background = change(&stage, |terminals| terminals.in_background());
  assert_eq!((is_there(&stage, CSV), in_background, goes_on(&stage)), (false, 1, 1));
}

fn types(screen: &mut Screen<'_>, keys: &[&str]) {
  for key in keys {
    screen.key(key);
  }
  screen.settle();
}

fn letters(letters: &[&str]) -> Vec<Input> {
  let letters = letters.iter().map(|&letter| Input::Typed(letter.into()));
  letters.collect()
}

#[test]
fn terminal_gets_all_that_was_typed_before_it_was_there() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  let held = stage.holds(is_open);
  let news = stage.holds_news();
  screen.desk.side.bring_back();
  screen.settle();
  screen.wait(TO_SEE_IT);
  screen.click("choice-terminal");
  screen.awaits_id(SCREEN);
  types(&mut screen, &["d", "i"]);
  held.go();
  screen.until("it is typed", |_| typed(&stage) == letters(&["d", "i"]));
  types(&mut screen, &["r"]);
  screen.until("the rest as well", |_| typed(&stage) == letters(&["d", "i", "r"]));
  drop(news);
}

#[test]
fn terminal_that_begins_anew_gets_what_was_typed_since_the_press() {
  let stage = stage();
  let mut screen = opened(&stage);
  something_runs(&stage);
  screen.wait(Duration::from_secs(3));
  screen.awaits_id("terminal-to-background");
  let held = stage.holds(is_move);
  types_after_the_move(&mut screen);
  let news = stage.holds_news();
  held.go();
  screen.until("the new one has it", |_| {
    change(&stage, |terminals| terminals.in_background()) == 1 && typed(&stage) == letters(&["l", "s"])
  });
  types(&mut screen, &["x"]);
  screen.until("the rest as well", |_| typed(&stage) == letters(&["l", "s", "x"]));
  drop(news);
}

fn types_after_the_move(screen: &mut Screen<'_>) {
  screen.click("terminal-to-background");
  screen.settle();
  screen.click(SCREEN);
  types(screen, &["l", "s"]);
}

#[test]
fn terminal_that_stays_gets_nothing_that_was_typed_for_a_new_one() {
  for is_refused in [true, false] {
    let stage = stage();
    let mut screen = opened(&stage);
    something_runs(&stage);
    screen.wait(Duration::from_secs(3));
    screen.awaits_id("terminal-to-background");
    let held = stage.holds(is_move);
    types_after_the_move(&mut screen);
    match is_refused {
      true => stage.refuses(is_move, "There is no place for its output."),
      false => change(&stage, |terminals| terminals.is(CSV, Shell::Works(Runs::Nothing))),
    }
    held.go();
    screen.awaits("What you have typed meanwhile was not sent");
    assert_eq!(screen.shows("There is no place for its output."), is_refused);
    screen.click(SCREEN);
    types(&mut screen, &["x"]);
    screen.until("it is typed", |_| !typed(&stage).is_empty());
    assert_eq!(typed(&stage), letters(&["x"]));
  }
}

#[test]
fn terminal_is_taken_over_and_given_back() {
  let stage = stage();
  let mut screen = opened(&stage);
  change(&stage, |terminals| {
    let codex = who("Codex");
    terminals.is_typed_in_by(CSV, Types::Agent(codex));
  });
  screen.awaits("is typing here");
  screen.click("terminal-strip-button");
  screen.awaits("can’t type here");
  screen.click("terminal-strip-button");
  screen.until("agents can type", |screen| !screen.shows("can’t type here"));
}
