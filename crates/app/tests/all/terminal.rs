use std::time::Duration;

use serde_json::Value;
use simpleharness::closing;
use simpleharness::place::{Pane, Place};
use simpleharness_link::approval::{Approval, Need};
use simpleharness_link::chat::{ChatId, Question};
use simpleharness_link::messages::Ask;
use simpleharness_link::terminal::{Input, Runs, Shell, Types, Wish};
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Step, ToolCall};
use simpleharness_ui::presses::TO_SEE_IT;

use crate::browser::{puts_the_pane_away, waits_for_approval};
use crate::panes::change as change_of_file;
use crate::support::conversation::{Conversation, who};
use crate::support::keeper::{MINI, connected};
use crate::support::scene::{self, CSV, FERRY_TIMES, HEIC, PARSER, csv_server_runs};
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
  assert_eq!(shown(&screen), Some(Pane::Tasks { task: Some(3) }));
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
  screen.desk.side.open(Pane::Tasks { task: Some(3) });
  screen.awaits_id("terminal-of-task-button");
  screen.click("terminal-of-task-button");
  screen.until("the other one is there", |_| {
    let shell = stage.world(|world| world.terminals.of(CSV).map(|open| open.terminal.shell.clone()));
    shell.is_some_and(|shell| matches!(shell, Shell::Works(Runs::Programs(runs)) if runs.command == SERVER))
  });
  screen.settle();
  assert_eq!(shown(&screen), Some(Pane::Terminal));

  let task = stage.world(|world| world.chat(CSV).unwrap().tasks.last().unwrap().clone());
  assert_eq!(task.command, "vim notes.md");
  screen.desk.side.open(Pane::Tasks { task: Some(task.id) });
  screen.awaits_id("terminal-of-task");
  stage.chat(CSV, |chat| chat.is_over(task.id, 0));
  screen.until("the strip is gone", |screen| !screen.is_there("terminal-of-task"));
  screen.desk.side.open(Pane::Tasks { task: Some(2) });
  screen.settle();
  assert!(!screen.is_there("terminal-of-task"), "an agent has started it");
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
  assert_eq!(typed(&stage).len(), 4);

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

#[test]
fn terminal_is_counted_before_the_window_closes_and_ends_with_everything() {
  let (stage, window) = (stage(), Window::new());
  stage.change(|world| {
    for chat in [CSV, PARSER] {
      world.chat_mut(chat).unwrap().tasks.clear();
    }
  });
  let mut screen = Screen::with(&stage, window.handle());
  screen.desk.side.widen(520.0, true);
  screen.open(CSV);
  opens_it(&mut screen);
  something_runs(&stage);
  screen.settle();
  closing::ask(&screen.desk);
  screen.awaits_id("closing");
  let asks = screen.text("closing");
  assert!(asks.contains("1 command"), "{asks}");
  screen.click("closing-stop");
  screen.until("it has ended", |_| !is_there(&stage, CSV));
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
