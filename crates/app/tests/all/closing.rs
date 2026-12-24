use std::sync::Arc;
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use lurq::app::events::MouseButton;
use simpleharness::closing;
use simpleharness::desk::Desk;
use simpleharness::known::Connection;
use simpleharness::place::{Dialog, Place};
use simpleharness::runner_gone::RunnerPage;
use simpleharness_link::chat::{ChatId, Now, Outcome};
use simpleharness_link::messages::Ask;
use simpleharness_link::runner::{Runner, RunnerError, Way};
use simpleharness_link::task::{Task, TaskState};
use simpleharness_ui::presses::DOUBLE;

use crate::support::conversation::{Conversation, who};
use crate::support::scene::{CSV, DUPLICATES, FERRY_TIMES, HEIC, LINKS, PARSER, ROUTES, SEARCH, stands};
use crate::support::screen::{SIZE, Screen};
use crate::support::stage::{Reach, Stage};
use crate::support::window::Window;

const SECOND: Duration = Duration::from_secs(1);
const LESS: Duration = Duration::from_millis(999);
const MISSING: &str = r"C:\Users\Kim\AppData\Local\Programs\simpleharness\simpleharness-runner.exe: The system cannot find the file specified. (os error 2)";
const WAITS: &str = "A question waits until you open simpleharness again.";
const STARTS: &str = "Starting the runner, which does the work…";
const AGAIN: &str = "The runner, which does the work, has stopped. Starting it again…";
const NOT_STARTED: &str = "The runner, which does the work, can’t be started:";

fn runs(chat: &mut Conversation, commands: u32) {
  for id in 1..=commands {
    chat.runs(Task {
      id,
      who: who("Codex"),
      call: format!("call-{id}"),
      command: "cargo watch".to_owned(),
      shell: "PowerShell".to_owned(),
      folder: FERRY_TIMES.to_owned(),
      description: None,
      background: true,
      begun: chat.at,
      state: TaskState::Running,
    });
  }
}

fn is_over(stage: &Stage, chat: ChatId) {
  stage.chat(chat, |chat| {
    stands(chat, Now::Idle, Some(Outcome::Done));
    chat.tasks.clear();
  });
}

fn idle() -> Stage {
  let stage = Stage::drawn();
  for chat in [CSV, PARSER] {
    is_over(&stage, chat);
  }
  stage
}

fn busy() -> Stage {
  let stage = idle();
  stage.chat(PARSER, |chat| stands(chat, Now::Waiting, None));
  stage.chat(CSV, |chat| stands(chat, Now::Working, None));
  stage.chat(DUPLICATES, |chat| runs(chat, 1));
  stage.chat(LINKS, |chat| runs(chat, 1));
  stage.chat(SEARCH, |chat| runs(chat, 2));
  stage
}

fn asks<'s>(stage: &'s Stage, window: &Window) -> Screen<'s> {
  let mut screen = Screen::with(stage, window.handle());
  closing::ask(&screen.desk);
  screen.settle();
  assert!(screen.is_there("closing"));
  window.asked();
  screen
}

fn is_open(desk: &Desk) -> bool {
  let open = desk.dialogs.all().get_untracked();
  open.iter().any(|opened| *opened.dialog() == Dialog::Closing)
}

fn stops(stage: &Stage) -> usize {
  stage.asked(|ask| matches!(ask, Ask::StopAll).then_some(())).len()
}

fn in_order(texts: &str, parts: &[&str]) {
  let mut at = 0;
  for part in parts {
    let found = texts[at..].find(part);
    at += found.unwrap_or_else(|| panic!("“{part}” is not in its place in “{texts}”")) + part.len();
  }
}

#[test]
fn closing_needs_no_question_if_nothing_runs() {
  let (stage, window) = (idle(), Window::new());
  let desk = stage.desk_of(window.handle());
  stage.until("the runner is there", || desk.known.is_there());
  closing::watch(&desk);
  window.asked();
  closing::ask(&desk);
  assert_eq!((window.asked(), is_open(&desk)), (1, false));
}

#[test]
fn closing_needs_no_question_without_a_runner() {
  let (stage, window) = (busy(), Window::new());
  let desk = stage.desk_of(window.handle());
  stage.until("the runner is there", || desk.known.is_there());
  stage.reach(Reach::Fails(MISSING.to_owned()));
  stage.crash();
  stage.until("it is gone", || desk.known.is_away());
  assert!(
    desk
      .known
      .chats()
      .get_untracked()
      .iter()
      .any(|shown| shown.commands > 0)
  );
  closing::ask(&desk);
  assert_eq!((window.asked(), is_open(&desk)), (1, false));

  stage.reach(Reach::Waits);
  let desk = stage.desk_of(window.handle());
  closing::ask(&desk);
  assert_eq!((window.asked(), is_open(&desk)), (1, false), "it never was there");
}

#[test]
fn closing_brings_the_window_back_and_asks_once() {
  let (stage, window) = (busy(), Window::new());
  let mut screen = Screen::with(&stage, window.handle());
  let form = Dialog::Server { server: None };
  screen.desk.dialogs.open(form.clone());
  screen.settle();
  window.asked();
  closing::ask(&screen.desk);
  assert_eq!(window.asked(), 1);
  closing::ask(&screen.desk);
  screen.settle();
  let open = screen.desk.dialogs.all().get_untracked();
  let open: Vec<_> = open.iter().map(|opened| opened.dialog().clone()).collect();
  assert_eq!(open, [form, Dialog::Closing]);
}

#[test]
fn closing_lists_first_what_waits_and_then_what_works() {
  let (stage, window) = (busy(), Window::new());
  let mut screen = asks(&stage, &window);
  let parts = [
    "Keep working without the window?",
    "Winter timetable parser",
    "ferry-times",
    "waits for you",
    "Last CSV row missing",
    "ferry-times",
    "working",
    "Skip duplicate imports from two cameras",
    "photo-sorter",
    "1 command",
    "Show more · 2",
    WAITS,
    "Stop everything and close",
    "Close and keep working",
  ];
  in_order(&screen.text("closing"), &parts);
  assert_eq!(screen.focus().as_deref(), Some("closing-keep"));

  screen.click("closing-more");
  let texts = screen.text("closing");
  in_order(
    &texts,
    &[
      "1 command",
      "Broken links on mobile",
      "notes-site",
      "1 command",
      "Move search to header",
      "2 commands",
    ],
  );
}

#[test]
fn closing_follows_what_goes_on_meanwhile() {
  let (stage, window) = (busy(), Window::new());
  let mut screen = asks(&stage, &window);
  is_over(&stage, PARSER);
  screen.settle();
  let texts = screen.text("closing");
  assert!(
    !texts.contains("Winter timetable parser") && !texts.contains(WAITS),
    "{texts}"
  );
  in_order(&texts, &["Last CSV row missing", "Show more · 1"]);

  stage.chat(ROUTES, |chat| stands(chat, Now::Waiting, None));
  screen.settle();
  in_order(
    &screen.text("closing"),
    &["Speed up route search", "Last CSV row missing", "Show more · 2", WAITS],
  );

  for chat in [CSV, ROUTES, DUPLICATES, LINKS, SEARCH] {
    is_over(&stage, chat);
  }
  screen.settle();
  assert!(!screen.is_there("closing-more"));
  screen.click("closing-stop");
  assert_eq!((window.asked(), stops(&stage)), (1, 0));
}

#[test]
fn closing_does_not_render_for_what_changes_in_other_chats() {
  let (stage, window) = (busy(), Window::new());
  let mut screen = asks(&stage, &window);
  let renders = screen.renders(|screen| {
    stage.chat(HEIC, |chat| chat.said("Read them again."));
    screen.settle();
  });
  assert!(!renders.keys().any(|name| name.ends_with("::Closing")), "{renders:?}");
}

#[test]
fn closing_leaves_everything_running_if_told_so() {
  let (stage, window) = (busy(), Window::new());
  let mut screen = asks(&stage, &window);
  screen.key("Enter");
  screen.settle();
  assert_eq!((window.asked(), stops(&stage)), (1, 0));
}

#[test]
fn closing_hears_nothing_of_the_double_click_that_led_to_it() {
  for button in ["closing-stop", "closing-keep"] {
    let (stage, window) = (busy(), Window::new());
    let mut screen = asks(&stage, &window);
    let (x, y) = screen.bounds(button).center();
    let press = |screen: &mut Screen| {
      screen.click_at(x, y, MouseButton::Left, 1);
      screen.settle();
    };
    screen.key("Esc");
    screen.settle();
    assert!(!is_open(&screen.desk));
    press(&mut screen);
    closing::ask(&screen.desk);
    screen.settle();
    window.asked();
    screen.wait(DOUBLE / 2);
    press(&mut screen);
    assert!(is_open(&screen.desk));
    assert_eq!((window.asked(), stops(&stage)), (0, 0), "{button}");

    screen.wait(DOUBLE);
    press(&mut screen);
    screen.until("it is closed", |_| window.asked() == 1);
  }
}

#[test]
fn closing_waits_until_everything_has_stopped() {
  let (stage, window) = (busy(), Window::new());
  let mut screen = asks(&stage, &window);
  let held = stage.holds_replies(|ask| matches!(ask, Ask::StopAll));
  let news = stage.holds_news();
  screen.key("Shift+Tab");
  assert_eq!(screen.focus().as_deref(), Some("closing-stop"));
  screen.key("Enter");
  screen.settle();
  for id in ["closing-stop", "closing-keep"] {
    screen.click(id);
  }
  screen.key("Enter");
  screen.settle();
  assert_eq!((window.asked(), stops(&stage)), (0, 1));

  held.go();
  screen.until("it is closed", |_| window.asked() == 1);
  assert_eq!(screen.desk.known.chats().get_untracked()[0].chat.now, Now::Working);
  drop(news);
}

#[test]
fn closing_says_why_not_everything_was_stopped() {
  let (stage, window) = (busy(), Window::new());
  let mut screen = asks(&stage, &window);
  stage.refuses(|ask| matches!(ask, Ask::StopAll), "The agent does not listen.");
  screen.key("Shift+Tab");
  screen.key("Enter");
  screen.settle();
  assert!(screen.text("closing").contains("The agent does not listen."));
  assert_eq!((window.asked(), screen.focus().as_deref()), (0, Some("closing-stop")));

  stage.obeys();
  screen.key("Enter");
  screen.settle();
  assert_eq!((window.asked(), stops(&stage)), (1, 2));
}

#[test]
fn closing_leaves_the_window_open_with_esc_and_the_cross() {
  for stops_first in [false, true] {
    for way in ["Esc", "dialog-close"] {
      let (stage, window) = (busy(), Window::new());
      let mut screen = asks(&stage, &window);
      let held = stage.holds_replies(|ask| matches!(ask, Ask::StopAll));
      if stops_first {
        screen.click("closing-stop");
        screen.settle();
      }
      match way {
        "Esc" => screen.key("Esc"),
        cross => screen.click(cross),
      }
      screen.settle();
      held.go();
      screen.settle();
      assert_eq!(
        (window.asked(), is_open(&screen.desk)),
        (0, false),
        "{way}, {stops_first}"
      );
    }
  }
}

fn goes(stage: &Stage, screen: &mut Screen, how: Reach) {
  stage.reach(how);
  stage.crash();
  screen.until("the runner has gone", |screen| !screen.desk.known.is_there());
  screen.settle();
}

#[test]
fn closing_line_says_after_a_second_that_the_runner_starts_again() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  goes(&stage, &mut screen, Reach::Waits);
  screen.wait(LESS);
  assert!(!screen.shows(AGAIN));
  screen.wait(SECOND - LESS);
  assert!(screen.shows(AGAIN));
  assert!(!screen.is_there("runner-try-again"));

  stage.reach(Reach::Works);
  screen.until("the runner is there", |screen| screen.desk.known.is_there());
  screen.settle();
  assert!(!screen.shows(AGAIN));
}

#[test]
fn closing_line_says_why_the_runner_does_not_start() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let draft = screen.desk.known.shown().get_untracked().draft.text.clone();
  draft.set("Do the tests also cover an empty file?".to_owned());
  goes(&stage, &mut screen, Reach::Fails(MISSING.to_owned()));
  screen.awaits(NOT_STARTED);
  assert!(screen.shows(&format!("{NOT_STARTED}\n{MISSING}")));

  let to_the_box = screen.desk.places.message_box().get_untracked();
  stage.reach(Reach::Waits);
  screen.click("runner-try-again");
  screen.settle();
  assert!(screen.shows(MISSING), "it does not flicker while it is tried");
  stage.reach(Reach::Fails("Access is denied. (os error 5)".to_owned()));
  screen.awaits("Access is denied. (os error 5)");
  assert_eq!(screen.focus().as_deref(), Some("runner-try-again"));
  assert_eq!(screen.desk.places.message_box().get_untracked(), to_the_box);

  stage.reach(Reach::Works);
  screen.key("Enter");
  screen.until("the runner is there", |screen| screen.desk.known.is_there());
  screen.settle();
  assert!(!screen.shows(NOT_STARTED));
  assert_eq!(draft.get_untracked(), "Do the tests also cover an empty file?");
  assert_eq!(screen.desk.places.message_box().get_untracked(), to_the_box + 1);
}

#[test]
fn closing_leaves_the_focus_where_it_is_if_the_runner_comes_back() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  goes(&stage, &mut screen, Reach::Fails(MISSING.to_owned()));
  screen.awaits(NOT_STARTED);
  let to_the_box = screen.desk.places.message_box().get_untracked();
  stage.reach(Reach::Works);
  screen.desk.known.try_again();
  screen.until("the runner is there", |screen| screen.desk.known.is_there());
  screen.settle();
  assert!(!screen.is_there("runner-try-again"));
  assert_eq!(screen.desk.places.message_box().get_untracked(), to_the_box);
}

#[test]
fn closing_page_says_that_the_runner_starts_and_why_it_does_not() {
  let stage = Stage::drawn();
  stage.reach(Reach::Waits);
  let mut screen = Screen::on(&stage);
  screen.settle();
  screen.wait(LESS);
  assert!(!screen.shows(STARTS));
  screen.wait(SECOND - LESS);
  assert!(screen.shows(STARTS));
  assert!(!screen.is_there("runner-try-again"));

  let denied = MISSING.replace(
    "The system cannot find the file specified. (os error 2)",
    "Access is denied. (os error 5)",
  );
  stage.reach(Reach::Fails(denied.clone()));
  screen.awaits(NOT_STARTED);
  assert!(screen.shows(&format!("{NOT_STARTED}\n{denied}")) && !screen.shows(STARTS));

  stage.reach(Reach::Works);
  screen.click("runner-try-again");
  screen.until("the window begins", |screen| {
    screen.desk.known.has_begun().get_untracked()
  });
  screen.settle();
  assert!(!screen.is_there("runner-try-again"));
  assert!(matches!(
    screen.desk.places.now().get_untracked(),
    Place::NewChat { .. }
  ));
}

struct Older;

impl Runner for Older {
  fn name(&self) -> &str {
    "This PC"
  }

  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>> {
    let (name, version) = (self.name().to_owned(), "0.3.0".to_owned());
    async move { Err(RunnerError::OtherVersion { name, version }) }.boxed()
  }
}

#[test]
fn closing_page_says_what_another_version_means() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let older = Desk::new(
    Arc::new(Older),
    stage.clock.clone(),
    desk.outside.clone(),
    Window::new().handle(),
    stage.runtime(),
  );
  stage.until("it is asked", || {
    matches!(older.known.connection().get_untracked(), Connection::Gone { .. })
  });
  let mut screen = Screen::of(&stage, SIZE, move |ctx| {
    ctx.provide(older.clone());
    ctx.mount::<RunnerPage>(())
  });
  screen.settle();
  let says = "This PC runs version 0.3.0 and is still working. Try again when it is done.";
  assert!(screen.shows(says), "{}", screen.texts());
  assert!(screen.is_there("runner-try-again"));
}
