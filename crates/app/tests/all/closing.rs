use std::time::Duration;

use lurq::app::events::MouseButton;
use lurq::layout::quad::QuadContent;
use simpleharness::closing;
use simpleharness::desk::Desk;
use simpleharness::known::Connection;
use simpleharness::place::{Dialog, Place};
use simpleharness_link::chat::{ChatId, Message, Now, Outcome};
use simpleharness_link::later::Times;
use simpleharness_link::messages::{Ask, TakenOut};
use simpleharness_link::task::{Task, TaskState};
use simpleharness_ui::presses::DOUBLE;

use crate::support::conversation::{Conversation, who};
use crate::support::later::with;
use crate::support::scene::{
  CSV, DUPLICATES, FERRY_TIMES, HEIC, LINKS, PARSER, PHOTO_SORTER, ROUTES, SEARCH, claude, stands, time,
};
use crate::support::screen::Screen;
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
      from_terminal: false,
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

fn goes_on(stage: &Stage) -> usize {
  stage.asked(|ask| matches!(ask, Ask::KeepWorking).then_some(())).len()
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
  // Something can be planned that the question does not name.
  screen.until("it is closed", |_| window.asked() == 1);
  assert_eq!((stops(&stage), goes_on(&stage)), (1, 0));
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
  assert_eq!(window.asked(), 1);
  // Another window can have stopped everything meanwhile.
  screen.until("the runner is told", |_| goes_on(&stage) == 1);
  assert_eq!(stops(&stage), 0);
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
  assert_eq!(goes_on(&stage), 1, "the window is still there");

  stage.obeys();
  screen.key("Enter");
  screen.settle();
  assert_eq!((window.asked(), stops(&stage), goes_on(&stage)), (1, 2, 1));
}

#[test]
fn closing_stops_everything_also_in_a_runner_that_only_starts_again() {
  let (stage, window) = (busy(), Window::new());
  let mut screen = asks(&stage, &window);
  goes(&stage, &mut screen, Reach::Waits);
  screen.click("closing-stop");
  screen.wait(SECOND * 2);
  screen.settle();
  assert_eq!(
    (window.asked(), stops(&stage)),
    (0, 0),
    "something may be planned there"
  );
  stage.reach(Reach::Works);
  screen.until("it is closed", |_| window.asked() == 1);
  assert_eq!((stops(&stage), goes_on(&stage)), (1, 0));
}

#[test]
fn closing_waits_for_no_runner_that_cannot_start() {
  for is_gone_before in [false, true] {
    let (stage, window) = (busy(), Window::new());
    let mut screen = asks(&stage, &window);
    goes(&stage, &mut screen, Reach::Waits);
    if !is_gone_before {
      screen.click("closing-stop");
      screen.settle();
      assert_eq!(window.asked(), 0);
    }
    stage.reach(Reach::Fails(MISSING.to_owned()));
    screen.until("it is given up", |screen| {
      screen.desk.known.is_away() && !screen.desk.known.is_there()
    });
    if is_gone_before {
      screen.awaits(NOT_STARTED);
      screen.click("closing-stop");
    }
    screen.until("it is closed", |_| window.asked() == 1);
    assert_eq!(stops(&stage), 0);
  }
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
      assert_eq!(goes_on(&stage), usize::from(stops_first), "{way}: the window stays");
    }
  }
}

#[test]
fn closing_stops_nothing_in_the_next_runner_once_the_window_is_to_stay() {
  for way in ["Esc", "dialog-close"] {
    let (stage, window) = (busy(), Window::new());
    let mut screen = asks(&stage, &window);
    goes(&stage, &mut screen, Reach::Waits);
    screen.click("closing-stop");
    screen.settle();
    match way {
      "Esc" => screen.key("Esc"),
      cross => screen.click(cross),
    }
    screen.settle();
    stage.reach(Reach::Works);
    screen.until("the next runner is there", |screen| screen.desk.known.is_there());
    screen.settle();
    assert_eq!((window.asked(), is_open(&screen.desk)), (0, false), "{way}");
    assert_eq!((stops(&stage), goes_on(&stage)), (0, 0), "{way}");
  }
}

#[test]
fn closing_goes_by_the_last_press_if_everything_was_to_stop_twice() {
  for stays in [false, true] {
    let (stage, window) = (busy(), Window::new());
    let mut screen = asks(&stage, &window);
    let held = stage.holds_replies(|ask| matches!(ask, Ask::StopAll));
    let _news = stage.holds_news();
    screen.click("closing-stop");
    screen.settle();
    screen.key("Esc");
    screen.settle();
    closing::ask(&screen.desk);
    screen.settle();
    window.asked();
    screen.wait(DOUBLE);
    screen.click("closing-stop");
    screen.settle();
    if stays {
      screen.key("Esc");
      screen.settle();
    }
    held.go();
    screen.settle();
    let expected = if stays { (0, 2, 1) } else { (1, 2, 0) };
    assert_eq!((window.asked(), stops(&stage), goes_on(&stage)), expected);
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

#[test]
fn closing_page_says_what_an_older_version_means() {
  let stage = Stage::drawn();
  stage.reach(Reach::Older("0.3.0".to_owned()));
  let mut screen = Screen::on(&stage);
  screen.until("it is asked", |screen| screen.is_there("runner-try-again"));
  let says = "An older runner, version 0.3.0, is still working. The window waits until it is done, and then goes on by \
              itself.";
  assert!(screen.shows(says), "{}", screen.texts());
  screen.picture("older-runner");
  stage.reach(Reach::Works);
  screen.wait(SECOND * 3);
  screen.until("the window begins", |screen| {
    screen.desk.known.has_begun().get_untracked()
  });
}

const PLANNED: &str = "If you stop everything, they are not sent until you open simpleharness again.";

pub fn plans(chat: &mut Conversation, next: &str, agent: Option<&str>) -> u64 {
  let times = Times {
    next: time(next),
    every: None,
    clock: next[11..].to_owned(),
    end: None,
  };
  let taken = TakenOut {
    message: Message::default(),
    with: with(&claude()),
    times: None,
  };
  chat.is_planned(taken, claude(), times, agent)
}

fn does_not_ask(stage: &Stage) {
  let window = Window::new();
  let desk = stage.desk_of(window.handle());
  stage.until("the runner is there", || desk.known.is_there());
  closing::ask(&desk);
  assert_eq!((window.asked(), is_open(&desk)), (1, false));
}

#[test]
fn closing_names_the_chats_with_planned_messages_below_those_that_work() {
  let (stage, window) = (idle(), Window::new());
  stage.chat(PARSER, |chat| stands(chat, Now::Waiting, None));
  stage.chat(CSV, |chat| stands(chat, Now::Working, None));
  let evening = stage.chat(ROUTES, |chat| plans(chat, "2026-03-12 14:50", None));
  stage.chat(HEIC, |chat| {
    plans(chat, "2026-03-16 09:00", Some("Claude Code"));
    plans(chat, "2026-03-13 09:00", None);
  });
  let mut screen = asks(&stage, &window);
  let says = format!("{WAITS} Messages are planned in 2 chats. {PLANNED}");
  let parts = [
    "Winter timetable parser",
    "waits for you",
    "Last CSV row missing",
    "working",
    "Speed up route search",
    "ferry-times",
    "today at 14:50",
    "Show more · 1",
    &says,
  ];
  in_order(&screen.text("closing"), &parts);
  screen.leave();
  screen.picture("closing-with-planned");
  screen.click("closing-more");
  screen.settle();
  let all = screen.text("closing");
  in_order(&all, &["today at 14:50", "Read HEIC photo dates", "tomorrow at 9:00"]);

  // It works in a chat that is there already, and is counted all the same.
  stage.chat(CSV, |chat| {
    plans(chat, "2026-03-19 09:00", None);
  });
  screen.settle();
  let all = screen.text("closing");
  assert_eq!(all.matches("Last CSV row missing").count(), 1);
  assert!(all.contains("Messages are planned in 3 chats."), "{all}");

  stage.chat(ROUTES, |chat| chat.is_due(evening));
  screen.settle();
  let all = screen.text("closing");
  in_order(&all, &["Speed up route search", "working", "Read HEIC photo dates"]);
  assert!(all.contains("Messages are planned in 2 chats."), "{all}");
}

#[test]
fn closing_asks_about_what_an_agent_has_planned_and_not_about_what_only_the_person_has() {
  let stage = idle();
  stage.chat(HEIC, |chat| {
    plans(chat, "2026-03-13 09:00", None);
  });
  does_not_ask(&stage);

  stage.chat(ROUTES, |chat| {
    plans(chat, "2026-03-12 14:50", Some("Codex"));
  });
  let window = Window::new();
  let mut screen = asks(&stage, &window);
  let all = screen.text("closing");
  let parts = [
    "Speed up route search",
    "today at 14:50",
    "Read HEIC photo dates",
    "photo-sorter",
    "tomorrow at 9:00",
    "Messages are planned in 2 chats.",
  ];
  in_order(&all, &parts);
  assert!(!all.contains(WAITS), "{all}");
  screen.leave();
  screen.picture("closing-with-only-planned");

  screen.wait(Duration::from_secs(10 * 3600));
  assert!(screen.text("closing").contains("today at 9:00"), "it is another day");
}

#[test]
fn closing_cuts_a_long_name_and_never_the_time() {
  let (stage, window) = (idle(), Window::new());
  let long = "Look every night whether all timetables of all harbours have come, and mend those that have not";
  stage.chat(ROUTES, |chat| {
    chat.listed.title = long.to_owned();
    plans(chat, "2027-12-28 14:50", Some("Codex"));
  });
  let mut screen = asks(&stage, &window);
  for width in [1280, 480] {
    screen.resize(width, 700);
    screen.settle();
    let painted = screen.painted().into_iter().filter_map(|quad| match quad.content {
      QuadContent::Text { text, .. } => Some(text),
      _ => None,
    });
    let painted: Vec<_> = painted.collect();
    assert!(
      painted.iter().any(|text| text == "28 December 2027 at 14:50"),
      "{painted:?}"
    );
    assert!(
      painted
        .iter()
        .any(|text| text.starts_with("Look every") && text.ends_with('…')),
      "{painted:?}"
    );
    assert_eq!(screen.sticks_out_of("closing"), Vec::<String>::new());
  }
}

#[test]
fn closing_asks_about_planned_messages_only_where_they_would_go() {
  let stage = idle();
  stage.chat(HEIC, |chat| {
    plans(chat, "2026-03-13 09:00", Some("Codex"));
  });
  let window = Window::new();
  let mut screen = Screen::with(&stage, window.handle());
  // The next runner has them again.
  goes(&stage, &mut screen, Reach::Waits);
  window.asked();
  closing::ask(&screen.desk);
  screen.settle();
  assert!(screen.text("closing").contains("Messages are planned in 1 chat."));
  screen.key("Esc");
  screen.settle();
  stage.reach(Reach::Fails(MISSING.to_owned()));
  screen.until("it cannot be started", |screen| {
    let connection = screen.desk.known.connection().get_untracked();
    matches!(connection, Connection::Gone { .. })
  });
  window.asked();
  closing::ask(&screen.desk);
  assert_eq!((window.asked(), is_open(&screen.desk)), (1, false));

  stage.reach(Reach::Works);
  stage.change(|world| world.settings.projects.retain(|project| project.folder != PHOTO_SORTER));
  does_not_ask(&stage);
}
