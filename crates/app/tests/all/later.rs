use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use lurq::app::events::MouseButton;
use lurq::core::Effect;
use lurq::layout::quad::QuadContent;
use serde_json::json;
use simpleharness::chat::attached::Read;
use simpleharness::known::OpenChat;
use simpleharness::place::Place;
use simpleharness_link::chat::{Begun, Entry, Message, What};
use simpleharness_link::commands::Command;
use simpleharness_link::later::{End, Every, First, Times, When};
use simpleharness_link::mail::Mail;
use simpleharness_link::messages::{Ask, TakenOut, With};
use simpleharness_link::turn::{Ended, Step};
use simpleharness_link::woken::{Held, Untold};
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::rows::Mark;
use simpleharness_ui::screen::PATIENCE;

use crate::mail::{of_docs, of_the_parser};
use crate::message_box::{both, looks_up_slowly, reads_slowly};
use crate::sidebar::mark;
use crate::support::conversation::Conversation;
use crate::support::later::with;
use crate::support::scene::{self, CSV, FERRY_TIMES, Far, PARSER, ROUTES, claude, codex, time};
use crate::support::screen::Screen;
use crate::support::stage::{Reach, Stage};
use crate::support::world::refusal;
use crate::woken::{tests_failed, untold};

const TEXT: &str = "message-text";
const LATER: &str = "message-later";
const MENU: &str = "message-later-menu";
const TIME: &str = "message-later-time";
const TIMES: &str = "message-later-times";
const SEND_AT: &str = "message-later-send";
const BANNER: &str = "message-editing";
const STOP: &str = "message-stop";
const LOG: &str = "Look at the log of the nightly import and mend what broke.";
const REVIEW: &str = "Review the change and run all tests.";
const FILES: &str = "Look whether the new files are there.";
const NOT_SENT: &str = "not sent";
/// `start.rs` lets a window be no smaller.
const LEAST: (u32, u32) = (720, 480);
const REST: Duration = Duration::from_millis(600);
const MOMENT: Duration = Duration::from_millis(20);
const BETWEEN_PARTS: f32 = 12.0;
const BETWEEN_BLOCKS: f32 = 40.0;

fn stage_of(until: Far) -> Stage {
  Stage::with(scene::world_with(scene::csv(until)))
}

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.open(CSV);
  screen.settle();
  screen
}

fn shown(screen: &Screen<'_>) -> OpenChat {
  screen.desk.known.shown().get_untracked()
}

fn times(next: &str, every: Option<Every>) -> Times {
  Times {
    next: time(next),
    every,
    clock: next[11..].to_owned(),
    end: None,
  }
}

fn message(text: &str) -> Message {
  Message {
    text: text.to_owned(),
    images: Vec::new(),
    command: None,
    device: None,
  }
}

fn plan(chat: &mut Conversation, text: &str, by: &Begun, times: Times) -> u64 {
  let taken = TakenOut {
    message: message(text),
    with: with(by),
    times: None,
  };
  chat.is_planned(taken, by.clone(), times, None)
}

fn nightly(chat: &mut Conversation) -> u64 {
  let weekdays = times("2026-03-13 09:00", Some(Every::Weekday));
  plan(chat, LOG, &claude(), weekdays)
}

fn in_the_evening(chat: &mut Conversation) -> u64 {
  plan(chat, REVIEW, &codex(), times("2026-03-12 18:30", None))
}

fn row(number: u64) -> String {
  format!("waiting-{number}")
}

fn rows(screen: &mut Screen<'_>) -> Vec<String> {
  screen.settle();
  let numbers = screen.ids("waiting-").into_iter().filter(|id| {
    let number = id.trim_start_matches("waiting-");
    number.bytes().all(|byte| byte.is_ascii_digit())
  });
  let numbers: Vec<String> = numbers.collect();
  let is_symbol = |char| ('\u{e000}'..='\u{f8ff}').contains(&char);
  let says = numbers.iter().map(|id| screen.text(id).replace(is_symbol, ""));
  says
    .map(|says| says.split_whitespace().collect::<Vec<_>>().join(" "))
    .collect()
}

#[track_caller]
fn has_rows(screen: &mut Screen<'_>, expected: &[&str]) {
  let mut now = Vec::new();
  screen.until(&format!("{expected:?}"), |screen| {
    now = rows(screen);
    now == expected
  });
}

fn presses(screen: &mut Screen<'_>, id: &str) {
  screen.settle();
  screen.wait(DOUBLE);
  screen.click(id);
}

fn writes(screen: &mut Screen<'_>, text: &str) {
  screen.click(TEXT);
  screen.write(text);
  screen.settle();
}

fn opens_the_menu(screen: &mut Screen<'_>) {
  presses(screen, LATER);
  screen.awaits_id(MENU);
  screen.settle();
}

fn opens_another_time(screen: &mut Screen<'_>) {
  opens_the_menu(screen);
  screen.click("message-later-another");
  screen.awaits_id(TIME);
  screen.settle();
}

fn opens_the_times(screen: &mut Screen<'_>) {
  screen.click(TIME);
  screen.awaits_id(TIMES);
  screen.settle();
}

fn picks_a_time(screen: &mut Screen<'_>, (hour, minute): (u8, u8)) {
  opens_the_times(screen);
  screen.click(&format!("{TIMES}-hour-{hour}"));
  screen.settle();
  screen.click(&format!("{TIMES}-minute-{minute}"));
  screen.settle();
  assert!(!screen.is_there(TIMES) && screen.is_there(MENU));
}

fn plans(stage: &Stage) -> Vec<(String, When)> {
  stage.asked(|ask| match ask {
    Ask::Plan { message, when, .. } => Some((message.text.clone(), when.clone())),
    _ => None,
  })
}

fn changed(stage: &Stage) -> Vec<(u64, String, With, Option<When>)> {
  stage.asked(|ask| match ask {
    Ask::ChangePlanned {
      planned,
      message,
      with,
      when,
      ..
    } => Some((*planned, message.text.clone(), with.clone(), when.clone())),
    _ => None,
  })
}

fn let_go(stage: &Stage) -> usize {
  stage
    .asked(|ask| matches!(ask, Ask::LetGoPlanned { .. }).then_some(()))
    .len()
}

fn hovers(screen: &mut Screen<'_>, id: &str, over: &str) -> bool {
  screen.leave();
  screen.hover(id);
  screen.wait(REST);
  screen.shows(over)
}

#[test]
fn later_message_is_planned_in_the_box_and_stands_above_it() {
  let stage = stage_of(Far::Fixed);
  let mut screen = opened(&stage);
  assert!(!screen.is_there(LATER), "nothing is in the box");
  writes(&mut screen, LOG);
  let (plus, clock) = (screen.bounds("message-attach"), screen.bounds(LATER));
  assert_eq!((clock.x - plus.x - plus.width, clock.y), (2.0, plus.y));
  opens_the_menu(&mut screen);
  screen.picture("send-later-menu");
  screen.click("message-later-hour");
  has_rows(&mut screen, &[&format!("{LOG} today at 15:20")]);
  assert_eq!(screen.value(TEXT), "");
  assert!(!screen.is_there(LATER) && !screen.is_there(STOP), "nobody works");
  assert_eq!(screen.focus().as_deref(), Some(TEXT));
  let in_an_hour = When {
    first: First::InMinutes(60),
    every: None,
  };
  assert_eq!(plans(&stage), [(LOG.to_owned(), in_an_hour)]);
  let said = |stage: &Stage| stage.asked(|ask| matches!(ask, Ask::Say { .. }).then_some(())).len();
  assert_eq!(said(&stage), 0);

  let number = screen.ids("waiting-").remove(0);
  presses(&mut screen, &format!("{number}-send"));
  screen.until("it is sent", |screen| rows(screen).is_empty() && screen.is_there(STOP));
}

#[test]
fn later_message_goes_at_a_day_and_a_time_that_are_chosen() {
  let stage = stage_of(Far::Fixed);
  let mut screen = opened(&stage);
  shown(&screen).draft.pictures.set(both().into());
  writes(&mut screen, LOG);
  opens_another_time(&mut screen);
  screen.click("message-later-repeat");
  screen.awaits_id("message-later-every-weekday");
  screen.settle();
  screen.click("message-later-every-weekday");
  screen.settle();
  opens_the_times(&mut screen);
  screen.hover(&format!("{TIMES}-minute-15"));
  screen.settle();
  screen.picture("send-later-a-time");
  screen.key("Esc");
  screen.settle();
  screen.click("message-later-day");
  screen.awaits_id("message-later-day-2");
  screen.settle();
  screen.click("message-later-day-2");
  screen.settle();
  picks_a_time(&mut screen, (18, 30));
  presses(&mut screen, SEND_AT);
  has_rows(
    &mut screen,
    &[&format!("{LOG} 2 pictures every weekday at 18:30, next on Monday")],
  );
  let when = When {
    first: First::At("2026-03-14T18:30".to_owned()),
    every: Some(Every::Weekday),
  };
  assert_eq!(plans(&stage), [(LOG.to_owned(), when)]);

  let row = screen.ids("waiting-").remove(0);
  presses(&mut screen, &format!("{row}-change"));
  screen.awaits_id(BANNER);
  let pictures = shown(&screen)
    .in_box()
    .pictures
    .with_untracked(|pictures| pictures.len());
  assert_eq!(pictures, 2);
}

#[test]
fn later_menu_fits_into_the_least_window() {
  let mut chat = scene::csv(Far::Fixed);
  nightly(&mut chat);
  in_the_evening(&mut chat);
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  screen.resize(LEAST.0, LEAST.1);
  screen.settle();
  writes(&mut screen, LOG);
  opens_another_time(&mut screen);
  for (line, list, choice) in [
    ("message-later-day", "message-later-days", "message-later-day-2"),
    (TIME, TIMES, "message-later-times-hour-10"),
    (
      "message-later-repeat",
      "message-later-repeats",
      "message-later-every-day",
    ),
  ] {
    screen.click(line);
    screen.awaits_id(list);
    screen.settle();
    screen.picture(&format!(
      "send-later-narrow{}",
      line.trim_start_matches("message-later")
    ));
    let (list, row) = (screen.bounds(list), screen.bounds(line));
    assert!(list.y >= 0.0 && list.height > 4.0 * 30.0, "{list:?}");
    assert_eq!(list.y + list.height, row.y - 4.0, "right above {line}");
    screen.click(choice);
    screen.settle();
    if line == TIME {
      screen.key("Esc");
      screen.settle();
    }
  }
  screen.click(SEND_AT);
  has_rows(
    &mut screen,
    &[
      &format!("{REVIEW} today at 18:30"),
      &format!("{LOG} every weekday at 9:00, next tomorrow"),
      &format!("{LOG} every day at 10:00, next on Saturday"),
    ],
  );
  assert_eq!(screen.sticks_out_of("waiting"), Vec::<String>::new());
}

#[test]
fn later_message_that_is_refused_stays_in_the_box() {
  let stage = stage_of(Far::Fixed);
  let mut screen = opened(&stage);
  stage.refuses(
    |ask| matches!(ask, Ask::Plan { .. }),
    "20 messages are planned in this chat already.",
  );
  writes(&mut screen, LOG);
  opens_the_menu(&mut screen);
  screen.click("message-later-tomorrow");
  screen.awaits("20 messages are planned in this chat already.");
  assert_eq!(screen.value(TEXT), LOG);
  has_rows(&mut screen, &[]);
  stage.obeys();
  opens_the_menu(&mut screen);
  screen.click("message-later-tomorrow");
  has_rows(&mut screen, &[&format!("{LOG} tomorrow at 9:00")]);
  assert!(!screen.shows("20 messages"));
}

#[test]
fn later_messages_stand_below_those_that_wait_and_have_no_arrow_while_an_agent_works() {
  let mut chat = scene::csv(Far::Delegated);
  let (series, evening) = (nightly(&mut chat), in_the_evening(&mut chat));
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  let keep = "Keep the old test for blank lines as well.";
  shown(&screen).chosen.set(Some(with(&claude())));
  screen.write(keep);
  screen.key("Enter");
  let evening_says = format!("{REVIEW} today at 18:30");
  let series_says = format!("{LOG} every weekday at 9:00, next tomorrow");
  has_rows(
    &mut screen,
    &[&format!("{keep} when Claude Code is done"), &evening_says, &series_says],
  );
  for number in [series, evening] {
    assert!(!screen.is_there(&format!("{}-send", row(number))));
  }
  screen.leave();
  screen.picture("messages-planned");
  stage.chat(CSV, |chat| chat.ends(Ended::Stopped));
  screen.until("nobody works", |screen| {
    screen.is_there(&format!("{}-send", row(series)))
  });
}

#[test]
fn later_message_that_was_missed_says_so_and_waits_for_the_arrow() {
  let mut chat = scene::csv(Far::Passed);
  let friday = plan(&mut chat, REVIEW, &codex(), times("2026-03-06 18:30", None));
  let today = Some(Every::Weekday);
  let series = plan(&mut chat, LOG, &claude(), times("2026-03-12 09:00", today));
  chat.is_missed(friday);
  chat.is_missed(series);
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  has_rows(
    &mut screen,
    &[
      &format!("{REVIEW} was for Friday at 18:30, {NOT_SENT}"),
      &format!("{LOG} was for today at 9:00, {NOT_SENT}"),
      &format!("{LOG} every weekday at 9:00, next tomorrow"),
    ],
  );
  screen.leave();
  screen.picture("message-missed");
  let ids: Vec<String> = screen.ids("waiting-");
  let missed = ids
    .iter()
    .find(|id| screen.text(id).contains("today at 9:00"))
    .unwrap()
    .clone();
  assert!(hovers(&mut screen, &format!("{missed}-remove"), "Remove this one"));
  assert!(hovers(
    &mut screen,
    &format!("{}-remove", row(series)),
    "Stop repeating"
  ));
  let (arrow, own) = (screen.bounds(&format!("{missed}-send")), screen.bounds(&missed));
  screen.hover_at(arrow.x - 40.0, own.center().1);
  screen.wait(REST);
  assert!(screen.shows("simpleharness was closed, or the computer was off or asleep"));

  presses(&mut screen, &format!("{missed}-remove"));
  presses(&mut screen, &format!("{}-send", row(friday)));
  has_rows(&mut screen, &[&format!("{LOG} every weekday at 9:00, next tomorrow")]);
  let said = stage.world(|world| {
    let entries = world.chat(CSV).unwrap().entries.clone();
    entries.into_iter().rev().find_map(|entry| match entry.what {
      What::Said(text) => Some(text),
      _ => None,
    })
  });
  assert_eq!(said.as_deref(), Some(REVIEW));
}

#[test]
fn later_message_that_an_agent_has_planned_says_when_it_ends() {
  let mut chat = scene::csv(Far::Passed);
  let taken = TakenOut {
    message: message(FILES),
    with: with(&claude()),
    times: None,
  };
  let times = Times {
    end: Some(End {
      last: time("2026-03-12 17:20"),
      times_left: 6,
    }),
    ..times("2026-03-12 14:50", Some(Every::Minutes(30)))
  };
  let number = chat.is_planned(taken, claude(), times, Some("Claude Code"));
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  has_rows(&mut screen, &[&format!("{FILES} every 30 minutes, next at 14:50")]);
  let (arrow, own) = (
    screen.bounds(&format!("{}-send", row(number))),
    screen.bounds(&row(number)),
  );
  screen.hover_at(arrow.x - 40.0, own.center().1);
  screen.wait(REST);
  assert!(screen.shows("6 times, the last today at 17:20"));
}

#[test]
fn later_message_is_changed_in_the_box_and_keeps_its_time() {
  let mut chat = scene::csv(Far::Fixed);
  let evening = in_the_evening(&mut chat);
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  writes(&mut screen, "Also the night bus");
  presses(&mut screen, &format!("{}-change", row(evening)));
  screen.awaits_id(BANNER);
  screen.settle();
  assert!(screen.shows("Changing the message for today at 18:30. Sending it keeps that time."));
  assert_eq!(screen.value(TEXT), REVIEW);
  assert_eq!(screen.focus().as_deref(), Some(TEXT));
  assert_eq!(shown(&screen).goes_with().unwrap().account, codex().account);
  has_rows(&mut screen, &[]);
  screen.key("End");
  screen.write(" Also those of the nightly import.");
  screen.leave();
  screen.picture("message-planned-changing");
  screen.wait(DOUBLE);
  screen.key("Enter");
  let whole = format!("{REVIEW} Also those of the nightly import.");
  has_rows(&mut screen, &[&format!("{whole} today at 18:30")]);
  assert!(!screen.is_there(BANNER) && !screen.is_there(STOP));
  assert_eq!(screen.value(TEXT), "Also the night bus");
  assert_eq!(changed(&stage), [(evening, whole.clone(), with(&codex()), None)]);

  for how in ["Escape", "message-stop-editing"] {
    let before = let_go(&stage);
    presses(&mut screen, &format!("{}-change", row(evening)));
    screen.awaits_id(BANNER);
    screen.settle();
    screen.wait(DOUBLE);
    screen.write("Not this. ");
    match how {
      "Escape" => screen.key("Escape"),
      cross => screen.click(cross),
    }
    has_rows(&mut screen, &[&format!("{whole} today at 18:30")]);
    assert_eq!(
      (let_go(&stage), screen.value(TEXT)),
      (before + 1, "Also the night bus".to_owned())
    );
  }
}

#[test]
fn later_message_gets_another_time_by_the_clock() {
  let mut chat = scene::csv(Far::Fixed);
  let series = nightly(&mut chat);
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  presses(&mut screen, &format!("{}-change", row(series)));
  screen.awaits("Changing the message that goes every weekday at 9:00. Sending it keeps that.");
  opens_another_time(&mut screen);
  assert!(
    screen.text(MENU).contains("Every weekday"),
    "it begins with what it has"
  );
  picks_a_time(&mut screen, (7, 30));
  screen.click(SEND_AT);
  has_rows(&mut screen, &[&format!("{LOG} every weekday at 7:30, next tomorrow")]);
  let when = When {
    first: First::At("2026-03-13T07:30".to_owned()),
    every: Some(Every::Weekday),
  };
  assert_eq!(changed(&stage), [(series, LOG.to_owned(), with(&claude()), Some(when))]);
  assert!(!screen.is_there(BANNER));
}

#[test]
fn later_message_that_an_agent_repeats_keeps_what_is_in_no_list() {
  let mut chat = scene::csv(Far::Fixed);
  let taken = TakenOut {
    message: message(FILES),
    with: with(&claude()),
    times: None,
  };
  let odd = Some(Every::Minutes(45));
  let number = chat.is_planned(taken, claude(), times("2026-03-13 09:07", odd), Some("Claude Code"));
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  let opens_its_page = |screen: &mut Screen<'_>| {
    presses(screen, &format!("{}-change", row(number)));
    screen.awaits_id(BANNER);
    screen.settle();
    opens_another_time(screen);
    let says = ["day", "time", "repeat"].map(|line| screen.text(&format!("message-later-{line}-detail")));
    assert_eq!(says, ["Tomorrow", "9:07", "Every 45 minutes"]);
  };
  opens_its_page(&mut screen);
  opens_the_times(&mut screen);
  for _ in [TIMES, MENU] {
    screen.key("Esc");
    screen.settle();
  }
  assert!(!screen.is_there(MENU) && screen.is_there(BANNER));
  screen.click(TEXT);
  screen.key("End");
  screen.write(" All of them.");
  screen.wait(DOUBLE);
  screen.key("Enter");
  let whole = format!("{FILES} All of them.");
  has_rows(
    &mut screen,
    &[&format!("{whole} every 45 minutes, next tomorrow at 9:07")],
  );

  opens_its_page(&mut screen);
  screen.click("message-later-day");
  screen.awaits_id("message-later-day-2");
  screen.settle();
  screen.click("message-later-day-2");
  screen.settle();
  screen.click(SEND_AT);
  screen.until("it is changed", |screen| !screen.is_there(BANNER));
  let on_saturday = When {
    first: First::At("2026-03-14T09:07".to_owned()),
    every: odd,
  };
  let expected = [None, Some(on_saturday)].map(|when| (number, whole.clone(), with(&claude()), when));
  assert_eq!(changed(&stage), expected);
}

#[test]
fn later_message_whose_time_comes_while_it_is_changed_gets_another_one() {
  let mut chat = scene::csv(Far::Fixed);
  let evening = in_the_evening(&mut chat);
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  presses(&mut screen, &format!("{}-change", row(evening)));
  screen.awaits_id(BANNER);
  opens_another_time(&mut screen);
  opens_the_times(&mut screen);
  screen.wait(Duration::from_secs(4 * 3600 + 11 * 60));
  screen.key("Esc");
  screen.settle();
  assert!(screen.text(MENU).contains("Today at 18:30 is over."));
  screen.click(SEND_AT);
  assert_eq!(changed(&stage), []);
  picks_a_time(&mut screen, (18, 35));
  screen.click(SEND_AT);
  has_rows(&mut screen, &[&format!("{REVIEW} today at 18:35")]);
  let when = When {
    first: First::At("2026-03-12T18:35".to_owned()),
    every: None,
  };
  assert_eq!(
    changed(&stage),
    [(evening, REVIEW.to_owned(), with(&codex()), Some(when))]
  );
}

#[test]
fn later_missed_message_can_get_another_time() {
  let mut chat = scene::csv(Far::Fixed);
  let missed = plan(&mut chat, REVIEW, &codex(), times("2026-03-12 09:00", None));
  chat.is_missed(missed);
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  presses(&mut screen, &format!("{}-change", row(missed)));
  screen.awaits_id(BANNER);
  opens_the_menu(&mut screen);
  screen.click("message-later-tomorrow");
  has_rows(&mut screen, &[&format!("{REVIEW} tomorrow at 9:00")]);
  assert!(!screen.is_there(BANNER));
  assert_eq!(plans(&stage).len(), 1);
}

#[test]
fn later_message_that_goes_while_somebody_wants_it_leaves_its_row() {
  let mut chat = scene::csv(Far::Fixed);
  let evening = in_the_evening(&mut chat);
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  writes(&mut screen, "Also the night bus");
  let news = stage.holds_news();
  stage.chat(CSV, |chat| chat.is_due(evening));
  presses(&mut screen, &format!("{}-change", row(evening)));
  news.go();
  screen.until("it has gone", |screen| rows(screen).is_empty());
  stage.rests();
  screen.settle();
  assert!(!screen.is_there(BANNER));
  assert_eq!(screen.value(TEXT), "Also the night bus");
}

fn is_hold(ask: &Ask) -> bool {
  matches!(ask, Ask::HoldPlanned { .. })
}

fn is_hold_of(number: u64) -> impl Fn(&Ask) -> bool {
  move |ask| matches!(ask, Ask::HoldPlanned { planned, .. } if *planned == number)
}

#[test]
fn later_message_is_in_the_box_once_however_often_its_pencil_is_pressed() {
  type Meanwhile = fn(&mut Screen<'_>);
  let all: [(&str, Meanwhile); 4] = [
    ("", |_| {}),
    ("Also the night bus", |screen| writes(screen, "Also the night bus")),
    ("", |screen| {
      screen.open(ROUTES);
      screen.open(CSV);
    }),
    ("", |screen| {
      screen.stage.crash();
      reaches_the_next_runner(screen);
    }),
  ];
  for (left, meanwhile) in all {
    let mut chat = scene::csv(Far::Fixed);
    let evening = in_the_evening(&mut chat);
    let stage = Stage::with(scene::world_with(chat));
    let mut screen = opened(&stage);
    let reply = stage.holds(is_hold);
    let pencil = format!("{}-change", row(evening));
    presses(&mut screen, &pencil);
    meanwhile(&mut screen);
    presses(&mut screen, &pencil);
    reply.go();
    screen.awaits_id(BANNER);
    screen.settle();
    assert_eq!(screen.value(TEXT), REVIEW);
    assert_eq!(screen.focus().as_deref(), Some(TEXT));
    screen.key("End");
    screen.write(" And mend them.");
    screen.wait(DOUBLE);
    screen.key("Enter");
    let whole = format!("{REVIEW} And mend them.");
    has_rows(&mut screen, &[&format!("{whole} today at 18:30")]);
    assert!(!screen.is_there(BANNER));
    assert_eq!(screen.value(TEXT), left);
    assert_eq!(changed(&stage), [(evening, whole, with(&codex()), None)]);
  }
}

#[test]
fn later_message_comes_into_the_box_once_the_runner_has_answered_it() {
  let stage = stage_of(Far::Fixed);
  let mut screen = opened(&stage);
  shown(&screen).chosen.set(Some(with(&codex())));
  writes(&mut screen, REVIEW);
  let reply = stage.holds_replies(|ask| matches!(ask, Ask::Plan { .. }));
  opens_the_menu(&mut screen);
  screen.click("message-later-tomorrow");
  has_rows(&mut screen, &[&format!("{REVIEW} tomorrow at 9:00")]);
  let own = screen.ids("waiting-").into_iter().find(|id| id.ends_with("-change"));
  presses(&mut screen, &own.unwrap());
  screen.settle();
  assert!(!screen.is_there(BANNER));
  reply.go();
  screen.awaits_id(BANNER);
  screen.settle();
  assert_eq!(screen.value(TEXT), REVIEW);
  assert_eq!(screen.focus().as_deref(), Some(TEXT));
  screen.wait(DOUBLE);
  screen.key("Escape");
  has_rows(&mut screen, &[&format!("{REVIEW} tomorrow at 9:00")]);
  assert_eq!(screen.value(TEXT), "");
}

const THREE_LINES: &str = "Look at the log of the night.\nMend what broke.\nThen run all tests.";

fn point(screen: &mut Screen<'_>, id: &str) -> (f32, f32) {
  screen.settle();
  screen.wait(DOUBLE);
  screen.hover(id);
  screen.settle();
  screen.bounds(id).center()
}

#[track_caller]
fn is_typed_into_the_box(screen: &mut Screen<'_>, words: &str, how: &str) {
  assert!(screen.is_there(BANNER), "{how}");
  assert_eq!(screen.focus().as_deref(), Some(TEXT), "{how}");
  screen.key("Ctrl+End");
  screen.write(" All of it.");
  assert_eq!(screen.value(TEXT), format!("{words} All of it."), "{how}");
}

#[test]
fn later_message_is_in_the_box_with_the_focus_after_a_double_click_on_its_pencil() {
  for (words, others) in [(REVIEW, 0), (REVIEW, 1), (REVIEW, 2), (REVIEW, 4), (THREE_LINES, 1)] {
    for place in 0..=others {
      let mut chat = scene::csv(Far::Fixed);
      let numbers = (0..=others).map(|at| {
        let says = if at == place { words } else { LOG };
        plan(&mut chat, says, &codex(), times(&format!("2026-03-12 18:3{at}"), None))
      });
      let numbers: Vec<u64> = numbers.collect();
      let stage = Stage::with(scene::world_with(chat));
      for pause in [Duration::ZERO, DOUBLE / 2] {
        let mut screen = opened(&stage);
        let how = format!("the row {place} beside {others} others, after {pause:?}");
        let (x, y) = point(&mut screen, &format!("{}-change", row(numbers[place])));
        screen.click_at(x, y, MouseButton::Left, 1);
        screen.settle();
        screen.wait(pause);
        screen.click_at(x, y, MouseButton::Left, 1);
        screen.settle();
        is_typed_into_the_box(&mut screen, words, &how);
        assert_eq!(rows(&mut screen).len(), others, "{how}");
        screen.wait(DOUBLE);
        screen.key("Escape");
        screen.until("it is back in its row", |screen| rows(screen).len() == others + 1);
      }
    }
  }
}

#[test]
fn later_message_that_comes_with_the_second_press_of_a_double_click_leaves_the_focus_in_the_box() {
  for comes_before_the_next_frame in [false, true] {
    let mut chat = scene::csv(Far::Fixed);
    let numbers = [in_the_evening(&mut chat), nightly(&mut chat)];
    let stage = Stage::with(scene::world_with(chat));
    let mut screen = opened(&stage);
    let hold = stage.holds(is_hold);
    let (x, y) = point(&mut screen, &format!("{}-change", row(numbers[0])));
    screen.click_at(x, y, MouseButton::Left, 1);
    screen.settle();
    match comes_before_the_next_frame {
      true => screen.before_the_next_frame(|screen| {
        screen.click_at(x, y, MouseButton::Left, 1);
        hold.go();
        stage.rests();
      }),
      false => {
        screen.click_at(x, y, MouseButton::Left, 1);
        screen.settle();
        hold.go();
        screen.awaits_id(BANNER);
      }
    }
    screen.settle();
    let how = format!("before the next frame: {comes_before_the_next_frame}");
    is_typed_into_the_box(&mut screen, REVIEW, &how);
  }
}

#[test]
fn later_message_that_comes_late_does_not_take_the_box_from_somebody_who_writes() {
  let mut chat = scene::csv(Far::Fixed);
  let evening = in_the_evening(&mut chat);
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  let pencil = format!("{}-change", row(evening));
  let hold = stage.holds(is_hold);
  presses(&mut screen, &pencil);
  screen.write("Also the night");
  hold.go();
  screen.until("it is let go", |_| let_go(&stage) == 1);
  screen.settle();
  screen.write(" bus goes at ten");
  screen.settle();
  assert!(!screen.is_there(BANNER));
  assert_eq!(screen.value(TEXT), "Also the night bus goes at ten");
  has_rows(&mut screen, &[&format!("{REVIEW} today at 18:30")]);

  presses(&mut screen, &pencil);
  screen.awaits_id(BANNER);
  screen.settle();
  assert_eq!(screen.value(TEXT), REVIEW);
}

#[test]
fn later_message_whose_pencil_was_pressed_last_is_on_top_however_late_it_comes() {
  for comes_in_order in [true, false] {
    let mut chat = scene::csv(Far::Fixed);
    let (series, evening) = (nightly(&mut chat), in_the_evening(&mut chat));
    let stage = Stage::with(scene::world_with(chat));
    let mut screen = opened(&stage);
    let (first, last) = (stage.holds(is_hold_of(series)), stage.holds(is_hold_of(evening)));
    for number in [series, evening] {
      presses(&mut screen, &format!("{}-change", row(number)));
    }
    if comes_in_order {
      first.go();
      screen.until("the first one is in the box", |screen| screen.value(TEXT) == LOG);
      last.go();
      screen.until("the last one is on top", |screen| screen.value(TEXT) == REVIEW);
      has_rows(&mut screen, &[]);
    } else {
      last.go();
      screen.until("the last one is in the box", |screen| screen.value(TEXT) == REVIEW);
      first.go();
      screen.until("the first one is let go", |_| let_go(&stage) == 1);
      has_rows(&mut screen, &[&format!("{LOG} every weekday at 9:00, next tomorrow")]);
      assert_eq!(screen.value(TEXT), REVIEW);
    }
    screen.wait(DOUBLE);
    screen.key("Escape");
    screen.settle();
    assert_eq!(screen.value(TEXT), if comes_in_order { LOG } else { "" });
  }
}

#[test]
fn later_message_whose_pencil_was_pressed_last_is_on_top_if_both_come_at_once() {
  for _ in 0..10 {
    let mut chat = scene::csv(Far::Fixed);
    let (series, evening) = (nightly(&mut chat), in_the_evening(&mut chat));
    let stage = Stage::with(scene::world_with(chat));
    let mut screen = opened(&stage);
    let both = stage.holds(is_hold);
    for number in [series, evening] {
      presses(&mut screen, &format!("{}-change", row(number)));
    }
    both.go();
    screen.awaits_id(BANNER);
    screen.settle();
    assert_eq!(screen.value(TEXT), REVIEW);
  }
}

#[test]
fn later_message_comes_over_one_that_waited_and_was_wanted_before() {
  let mut chat = scene::csv(Far::Delegated);
  let evening = in_the_evening(&mut chat);
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  shown(&screen).chosen.set(Some(with(&codex())));
  screen.write(FILES);
  screen.key("Enter");
  screen.until("it waits", |screen| rows(screen).len() == 2);
  let waiting = shown(&screen).waiting.get_untracked()[0].number;
  let first = stage.holds(|ask| matches!(ask, Ask::TakeOut { .. }));
  let last = stage.holds(is_hold);
  for number in [waiting, evening] {
    presses(&mut screen, &format!("{}-change", row(number)));
  }
  first.go();
  screen.until("the first one is in the box", |screen| screen.value(TEXT) == FILES);
  last.go();
  screen.until("the last one is on top", |screen| screen.value(TEXT) == REVIEW);
}

#[test]
fn later_message_comes_only_once_the_picture_of_the_box_is_read() {
  let mut chat = scene::csv(Far::Fixed);
  let evening = in_the_evening(&mut chat);
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  let read = Read {
    pictures: vec![scene::attached()],
    ..Read::default()
  };
  let reads = reads_slowly(&screen, 1, read);
  let pencil = format!("{}-change", row(evening));
  presses(&mut screen, &pencil);
  stage.rests();
  assert!(stage.asked(|ask| is_hold(ask).then_some(())).is_empty());
  drop(reads);
  let draft = shown(&screen).draft.clone();
  screen.until("the picture is there", |_| {
    draft.pictures.with_untracked(|own| own.len() == 1)
  });
  screen.wait(DOUBLE);
  presses(&mut screen, &pencil);
  screen.until("the message is in the box", |screen| screen.value(TEXT) == REVIEW);
}

#[test]
fn later_message_comes_with_the_next_press_after_an_answer_that_did_not_bring_it() {
  let mut chat = scene::csv(Far::Fixed);
  let evening = in_the_evening(&mut chat);
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  let pencil = format!("{}-change", row(evening));
  let hold = stage.holds(is_hold);
  presses(&mut screen, &pencil);
  screen.open(ROUTES);
  hold.go();
  screen.until("it is let go", |_| let_go(&stage) == 1);
  screen.open(CSV);
  has_rows(&mut screen, &[&format!("{REVIEW} today at 18:30")]);
  assert!(!screen.is_there(BANNER));

  stage.refuses(is_hold, "The disk is full.");
  presses(&mut screen, &pencil);
  screen.awaits("The disk is full.");
  stage.obeys();
  presses(&mut screen, &pencil);
  screen.awaits_id(BANNER);
  screen.settle();
  assert_eq!(screen.value(TEXT), REVIEW);
  has_rows(&mut screen, &[]);
}

#[test]
fn later_message_that_is_changed_in_one_window_is_in_no_other() {
  let mut chat = scene::csv(Far::Fixed);
  let evening = in_the_evening(&mut chat);
  let stage = Stage::with(scene::world_with(chat));
  let (mut one, mut two) = (opened(&stage), opened(&stage));
  let says = format!("{REVIEW} today at 18:30");
  has_rows(&mut two, &[&says]);
  presses(&mut one, &format!("{}-change", row(evening)));
  one.awaits_id(BANNER);
  has_rows(&mut two, &[]);
  one.wait(DOUBLE);
  one.key("Escape");
  has_rows(&mut one, &[&says]);
  has_rows(&mut two, &[&says]);
  presses(&mut two, &format!("{}-remove", row(evening)));
  has_rows(&mut one, &[]);

  stage.chat(CSV, |chat| _ = nightly(chat));
  one.until("both have it", |screen| rows(screen).len() == 1);
  has_rows(&mut two, &[&format!("{LOG} every weekday at 9:00, next tomorrow")]);
}

#[test]
fn later_message_is_held_by_the_next_runner_too_while_it_is_changed() {
  let mut chat = scene::csv(Far::Fixed);
  let evening = in_the_evening(&mut chat);
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  presses(&mut screen, &format!("{}-change", row(evening)));
  screen.awaits_id(BANNER);
  let held = |stage: &Stage| stage.asked(|ask| is_hold(ask).then_some(())).len();
  assert_eq!(held(&stage), 1);
  stage.chat(CSV, |chat| chat.lets_go_planned(evening));
  stage.crash();
  screen.until("it is held again", |_| held(&stage) == 2);
  screen.settle();
  has_rows(&mut screen, &[]);
  assert_eq!(screen.value(TEXT), REVIEW);
  screen.write(" And then?");
  screen.wait(DOUBLE);
  screen.key("Enter");
  screen.until("it is planned", |screen| rows(screen).len() == 1);
  assert_eq!(changed(&stage).len(), 1);
}

const GONE: &str = "This message is no longer planned: it has been sent or taken out.";

fn said(stage: &Stage) -> Vec<(String, usize, String)> {
  stage.asked(|ask| match ask {
    Ask::Say { message, with, .. } => Some((message.text.clone(), message.images.len(), with.account.clone())),
    _ => None,
  })
}

#[test]
fn later_message_that_is_no_longer_planned_says_so_and_can_be_sent_as_a_new_one() {
  for by_the_clock in [false, true] {
    let mut chat = scene::csv(Far::Fixed);
    let evening = in_the_evening(&mut chat);
    let stage = Stage::with(scene::world_with(chat));
    let mut screen = opened(&stage);
    writes(&mut screen, "Also the night bus");
    presses(&mut screen, &format!("{}-change", row(evening)));
    screen.awaits_id(BANNER);
    shown(&screen).in_box().pictures.set(both().into());
    screen.settle();
    screen.open(ROUTES);
    stage.chat(CSV, |chat| {
      chat.lets_go_planned(evening);
      chat.is_due(evening);
      chat.ends(Ended::Done);
    });
    stage.crash();
    screen.open(CSV);
    screen.settle();
    assert_eq!(screen.value(TEXT), REVIEW);
    screen.key("End");
    screen.write(" And mend them.");
    match by_the_clock {
      false => {
        screen.wait(DOUBLE);
        screen.key("Enter");
      }
      true => {
        opens_the_menu(&mut screen);
        screen.click("message-later-tomorrow");
      }
    }
    screen.awaits(GONE);
    screen.settle();
    assert_eq!(changed(&stage).len(), 1);
    assert!(!screen.is_there(BANNER));
    let whole = format!("{REVIEW} And mend them.\n\nAlso the night bus");
    assert_eq!(screen.value(TEXT), whole);
    assert_eq!(shown(&screen).in_box().pictures.with_untracked(|own| own.len()), 2);

    screen.key("Enter");
    screen.settle();
    assert_eq!(said(&stage), [], "it was the second press of a double click");
    screen.wait(DOUBLE);
    match by_the_clock {
      false => {
        screen.key("Enter");
        screen.until("it is sent", |screen| screen.value(TEXT).is_empty());
        assert_eq!(said(&stage), [(whole, 2, codex().account)]);
      }
      true => {
        opens_the_menu(&mut screen);
        screen.click("message-later-tomorrow");
        screen.until("it is planned", |screen| screen.value(TEXT).is_empty());
        assert_eq!(plans(&stage).len(), 1);
      }
    }
    assert!(!screen.shows(GONE));
  }
}

fn goes_back_to_before_the_last(stage: &Stage, screen: &mut Screen<'_>) {
  let said = |entry: &&Entry| matches!(entry.what, What::Said(_));
  let last = stage.world(|world| world.chat(CSV).unwrap().entries.iter().rfind(said).unwrap().number);
  presses(screen, &format!("under-{last}-back"));
  screen.awaits_id("go-back");
  presses(screen, "go-back");
  screen.until("it has gone back", |screen| !screen.is_there("go-back"));
  screen.settle();
}

#[test]
fn later_message_that_goes_with_its_part_of_the_chat_leaves_its_words_in_the_box() {
  let mut chat = scene::csv(Far::Passed);
  let taken = TakenOut {
    message: message(FILES),
    with: with(&claude()),
    times: None,
  };
  let of_an_agent = chat.is_planned(taken, claude(), times("2026-03-12 18:30", None), Some("Claude Code"));
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  presses(&mut screen, &format!("{}-change", row(of_an_agent)));
  screen.awaits_id(BANNER);
  screen.settle();
  screen.key("End");
  screen.write(" Every one.");
  goes_back_to_before_the_last(&stage, &mut screen);
  assert!(!screen.is_there(BANNER));
  let whole = format!("Run the tests and review the change.\n\n{FILES} Every one.");
  assert_eq!(screen.value(TEXT), whole);
  screen.wait(DOUBLE);
  screen.key("Enter");
  screen.until("it is sent", |screen| screen.value(TEXT).is_empty());
  assert_eq!(said(&stage).len(), 1);
  assert!(changed(&stage).is_empty() && !screen.shows(GONE));
}

#[test]
fn later_message_that_is_still_planned_stays_in_the_box_when_somebody_goes_back() {
  let mut chat = scene::csv(Far::Passed);
  nightly(&mut chat);
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  let change = screen.ids("waiting-").into_iter().find(|id| id.ends_with("-change"));
  presses(&mut screen, &change.unwrap());
  screen.awaits_id(BANNER);
  goes_back_to_before_the_last(&stage, &mut screen);
  assert!(screen.is_there(BANNER));
  assert_eq!(screen.value(TEXT), LOG);
}

#[test]
fn later_message_that_is_gone_leaves_the_one_below_it_in_the_box() {
  let mut chat = scene::csv(Far::Fixed);
  let (series, evening) = (nightly(&mut chat), in_the_evening(&mut chat));
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  presses(&mut screen, &format!("{}-change", row(series)));
  screen.until("the first one is in the box", |screen| screen.value(TEXT) == LOG);
  presses(&mut screen, &format!("{}-change", row(evening)));
  screen.until("the second one is in the box", |screen| screen.value(TEXT) == REVIEW);
  stage.chat(CSV, |chat| {
    chat.lets_go_planned(evening);
    chat.is_due(evening);
  });
  screen.settle();
  screen.wait(DOUBLE);
  screen.key("Enter");
  screen.awaits(GONE);
  screen.settle();
  assert!(screen.is_there(BANNER));
  assert_eq!(screen.value(TEXT), LOG);
  assert_eq!(shown(&screen).goes_with().unwrap().account, claude().account);
  screen.wait(DOUBLE);
  screen.key("Escape");
  screen.settle();
  assert_eq!(screen.value(TEXT), REVIEW);
}

const DRAFT: &str = "Also the night bus";
const MORE: &str = " And mend them.";

fn closes(screen: Screen<'_>) {
  let stage = screen.stage;
  stage.block_on(screen.desk.known.leave());
  drop(screen);
}

fn with_pictures(chat: &mut Conversation) -> u64 {
  let taken = TakenOut {
    message: Message {
      images: vec![
        scene::picture_of(60, 40, [214, 203, 178]),
        scene::picture_of(40, 60, [90, 120, 200]),
      ],
      ..message(REVIEW)
    },
    with: with(&codex()),
    times: None,
  };
  chat.is_planned(taken, codex(), times("2026-03-12 18:30", None), None)
}

fn pictures(screen: &Screen<'_>) -> Vec<String> {
  let ids = screen.ids("message-picture-");
  ids.into_iter().filter(|id| !id.ends_with("-remove")).collect()
}

fn is_changing(screen: &mut Screen<'_>, number: u64, more: &str) {
  presses(screen, &format!("{}-change", row(number)));
  screen.awaits_id(BANNER);
  screen.settle();
  screen.key("Ctrl+End");
  screen.write(more);
  screen.settle();
}

/// Right after a crash the window does not know of it yet, and the runner before still seems to be there.
fn reaches_the_next_runner(screen: &mut Screen<'_>) {
  screen.stage.settle();
  screen.until("the next runner is there", |screen| !screen.desk.known.is_away());
}

fn is_planned_as_it_was(stage: &Stage, number: u64, words: &str) {
  let planned = stage.world(|world| world.chat(CSV).unwrap().is_planned_as(number));
  assert_eq!(planned.as_deref(), Some(words), "for all others it is as it was");
}

#[test]
fn later_message_is_still_being_changed_when_the_window_is_opened_again() {
  let mut chat = scene::csv(Far::Fixed);
  let evening = with_pictures(&mut chat);
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  writes(&mut screen, DRAFT);
  is_changing(&mut screen, evening, MORE);
  shown(&screen).chosen.set(Some(with(&claude())));
  let first = pictures(&screen).remove(0);
  screen.click(&format!("{first}-remove"));
  screen.settle();
  let left = shown(&screen).in_box().pictures.get_untracked()[0].image.clone();
  closes(screen);
  is_planned_as_it_was(&stage, evening, REVIEW);
  assert_eq!(changed(&stage), []);

  let whole = format!("{REVIEW}{MORE}");
  for _ in 0..2 {
    let screen = opened(&stage);
    assert!(screen.is_there(BANNER));
    closes(screen);
  }
  let mut screen = opened(&stage);
  assert!(screen.text(BANNER).contains("Changing the message for today at 18:30."));
  assert_eq!(screen.value(TEXT), whole);
  assert_eq!(screen.focus().as_deref(), Some(TEXT));
  let there = shown(&screen).in_box().pictures.get_untracked();
  assert_eq!(there.iter().map(|own| own.image.clone()).collect::<Vec<_>>(), [left]);
  assert_eq!(shown(&screen).goes_with(), Some(with(&claude())));
  has_rows(&mut screen, &[]);

  screen.wait(DOUBLE);
  screen.key("Escape");
  has_rows(&mut screen, &[&format!("{REVIEW} 2 pictures today at 18:30")]);
  assert_eq!(screen.value(TEXT), DRAFT);
  assert_eq!(shown(&screen).chosen.get_untracked(), None);
  closes(screen);
  let screen = opened(&stage);
  assert!(!screen.is_there(BANNER));
  closes(screen);

  let mut screen = opened(&stage);
  is_changing(&mut screen, evening, MORE);
  closes(screen);
  let mut screen = opened(&stage);
  screen.wait(DOUBLE);
  screen.key("Enter");
  has_rows(&mut screen, &[&format!("{whole} 2 pictures today at 18:30")]);
  assert_eq!(screen.value(TEXT), DRAFT);
  assert_eq!(changed(&stage), [(evening, whole, with(&codex()), None)]);
  closes(screen);
  let mut screen = opened(&stage);
  assert!(!screen.is_there(BANNER));
  assert_eq!(screen.value(TEXT), DRAFT);
}

#[test]
fn later_message_as_long_as_a_log_is_still_being_changed_when_the_window_is_opened_again() {
  let line = "02:14:07 nightly import: line 1204 of ferries.csv has no date\n";
  for (planned, beside, stays_beside) in [(40_000, 0, true), (20_000, 30_000, true), (20_000, 50_000, false)] {
    let long = line.repeat(planned / line.len());
    let mut chat = scene::csv(Far::Fixed);
    let evening = plan(&mut chat, &long, &codex(), times("2026-03-12 18:30", None));
    let stage = Stage::with(scene::world_with(chat));
    let mut screen = opened(&stage);
    is_changing(&mut screen, evening, MORE);
    screen.open(ROUTES);
    let draft = "x".repeat(beside);
    shown(&screen).draft.text.set(draft.clone());
    closes(screen);
    is_planned_as_it_was(&stage, evening, &long);

    let how = format!("{planned} beside a draft of {beside}");
    let mut screen = Screen::on(&stage);
    screen.open(ROUTES);
    let expected = if stays_beside { draft } else { String::new() };
    assert!(shown(&screen).draft.text.get_untracked() == expected, "{how}");
    screen.open(CSV);
    screen.settle();
    assert!(screen.is_there(BANNER), "{how}");
    let whole = format!("{long}{MORE}");
    assert!(screen.value(TEXT) == whole, "{how}");
    screen.wait(DOUBLE);
    screen.key("Enter");
    screen.until("it is changed", |screen| !screen.is_there(BANNER));
    is_planned_as_it_was(&stage, evening, &whole);
  }
}

#[test]
fn later_message_is_still_being_changed_after_its_chat_was_left_or_the_runner_or_the_window_has_ended() {
  type Meanwhile = fn(Screen<'_>);
  let all: [(&str, Meanwhile); 4] = [
    ("the chat was left", |mut screen| {
      screen.open(ROUTES);
      closes(screen);
    }),
    ("the runner has ended first", |mut screen| {
      screen.stage.crash();
      reaches_the_next_runner(&mut screen);
      closes(screen);
    }),
    ("the runner has ended after it", |screen| {
      let stage = screen.stage;
      closes(screen);
      stage.crash();
    }),
    ("the window broke off", |mut screen| {
      let stage = screen.stage;
      screen.until("it is remembered", |screen| {
        screen.wait(Duration::from_secs(1));
        let kept = stage.world(|world| world.remembered.clone()).unwrap_or_default();
        kept["changing"].to_string().contains(MORE)
      });
      drop(screen);
      stage.chat(CSV, |chat| {
        let planned = chat.numbers_of_the_planned();
        planned.into_iter().for_each(|number| chat.lets_go_planned(number));
      });
    }),
  ];
  for (how, meanwhile) in all {
    let mut chat = scene::csv(Far::Fixed);
    let (series, evening) = (nightly(&mut chat), in_the_evening(&mut chat));
    let stage = Stage::with(scene::world_with(chat));
    let mut screen = opened(&stage);
    writes(&mut screen, DRAFT);
    is_changing(&mut screen, series, MORE);
    is_changing(&mut screen, evening, MORE);
    meanwhile(screen);
    is_planned_as_it_was(&stage, evening, REVIEW);
    let mut screen = opened(&stage);
    assert!(screen.is_there(BANNER), "{how}");
    has_rows(&mut screen, &[]);
    for expected in [&format!("{REVIEW}{MORE}"), &format!("{LOG}{MORE}"), DRAFT] {
      assert_eq!(screen.value(TEXT), *expected, "{how}");
      screen.wait(DOUBLE);
      screen.key("Escape");
      screen.settle();
    }
    has_rows(
      &mut screen,
      &[
        &format!("{REVIEW} today at 18:30"),
        &format!("{LOG} every weekday at 9:00, next tomorrow"),
      ],
    );
  }
}

#[test]
fn later_message_stays_in_the_box_while_one_that_waited_goes_back_as_the_window_closes() {
  let mut chat = scene::csv(Far::Delegated);
  let (series, evening) = (nightly(&mut chat), in_the_evening(&mut chat));
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  shown(&screen).chosen.set(Some(with(&codex())));
  screen.write(FILES);
  screen.key("Enter");
  screen.until("it waits", |screen| rows(screen).len() == 3);
  let waiting = shown(&screen).waiting.get_untracked()[0].number;
  for number in [series, waiting, evening] {
    is_changing(&mut screen, number, MORE);
  }
  closes(screen);
  let mut screen = opened(&stage);
  screen.until(
    "only the one that waits is in a row",
    |screen| matches!(&*rows(screen), [row] if row.contains(FILES) && !row.contains(MORE)),
  );
  for expected in [&format!("{REVIEW}{MORE}"), &format!("{LOG}{MORE}"), ""] {
    assert_eq!(screen.value(TEXT), *expected);
    screen.wait(DOUBLE);
    screen.key("Escape");
    screen.settle();
  }
}

#[test]
fn later_message_that_was_sent_or_changed_without_a_window_leaves_its_new_words_in_the_box() {
  type Meanwhile = fn(&mut Conversation, u64);
  let all: [(&str, Meanwhile, Option<&str>); 5] = [
    ("sent", |chat, number| chat.is_due(number), None),
    (
      "put off",
      |chat, number| chat.is_put_off(number, time("2026-03-13 18:30")),
      Some("tomorrow at 18:30"),
    ),
    ("missed", |chat, number| chat.is_missed(number), Some("was for")),
    ("taken out", |chat, number| chat.loses_planned(number), None),
    (
      "changed",
      |chat, number| chat.has_other_words(number, FILES),
      Some(FILES),
    ),
  ];
  for (how, meanwhile, row) in all {
    for more in [MORE, ""] {
      let mut chat = scene::csv(Far::Fixed);
      let evening = in_the_evening(&mut chat);
      let stage = Stage::with(scene::world_with(chat));
      let mut screen = opened(&stage);
      writes(&mut screen, DRAFT);
      is_changing(&mut screen, evening, more);
      closes(screen);
      stage.chat(CSV, |chat| {
        meanwhile(chat, evening);
        if how == "sent" {
          chat.ends(Ended::Done);
        }
      });
      let mut screen = opened(&stage);
      let how = format!("{how}, and {more:?} was written");
      assert!(!screen.is_there(BANNER), "{how}");
      let expected = match more {
        "" => DRAFT.to_owned(),
        more => format!("{REVIEW}{more}\n\n{DRAFT}"),
      };
      assert_eq!(screen.value(TEXT), expected, "{how}");
      assert_eq!(screen.focus().as_deref(), Some(TEXT), "{how}");
      let rows = rows(&mut screen);
      assert_eq!(rows.len(), row.iter().count(), "{how}: {rows:?}");
      assert!(row.is_none_or(|row| rows[0].contains(row)), "{how}: {rows:?}");
      screen.wait(DOUBLE);
      let before = said(&stage).len();
      screen.key("Enter");
      screen.until("it is sent", |screen| screen.value(TEXT).is_empty());
      assert_eq!(said(&stage)[before..].len(), 1, "{how}");
      assert_eq!(said(&stage)[before].0, expected, "{how}");
      assert_eq!(changed(&stage), []);
    }
  }
}

#[test]
fn later_message_that_somebody_else_has_changed_while_its_chat_was_left_leaves_its_new_words_in_the_box() {
  let mut chat = scene::csv(Far::Fixed);
  let evening = in_the_evening(&mut chat);
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  writes(&mut screen, DRAFT);
  is_changing(&mut screen, evening, MORE);
  screen.open(ROUTES);
  stage.crash();
  stage.chat(CSV, |chat| {
    chat.lets_go_planned(evening);
    chat.has_other_words(evening, FILES);
  });
  reaches_the_next_runner(&mut screen);
  screen.open(CSV);
  has_rows(&mut screen, &[&format!("{FILES} today at 18:30")]);
  assert!(!screen.is_there(BANNER));
  assert_eq!(screen.value(TEXT), format!("{REVIEW}{MORE}\n\n{DRAFT}"));
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Comes {
  WhileTheChatIsLeft,
  WhileTheWordsGoOver,
  Afterwards,
}

#[test]
fn later_message_that_somebody_else_has_changed_leaves_the_picture_that_was_on_its_way_in_the_box() {
  for comes in [Comes::WhileTheChatIsLeft, Comes::WhileTheWordsGoOver, Comes::Afterwards] {
    for more in ["", MORE] {
      let mut chat = scene::csv(Far::Fixed);
      let evening = in_the_evening(&mut chat);
      let stage = Stage::with(scene::world_with(chat));
      let mut screen = opened(&stage);
      is_changing(&mut screen, evening, more);
      let read = Read {
        pictures: vec![scene::attached()],
        ..Read::default()
      };
      let mut reads = Some(reads_slowly(&screen, 1, read));
      let chat = shown(&screen);
      let changed = chat.in_box_untracked();
      let is_read = move || changed.pictures.with_untracked(|all| !all.is_empty());
      screen.open(ROUTES);
      stage.crash();
      stage.chat(CSV, |chat| {
        chat.lets_go_planned(evening);
        chat.has_other_words(evening, FILES);
      });
      reaches_the_next_runner(&mut screen);
      let mut holds_up = None;
      match comes {
        Comes::WhileTheChatIsLeft => {
          drop(reads.take());
          screen.until("it is read", |_| is_read());
        }
        Comes::WhileTheWordsGoOver => {
          let (words, reads) = (chat.draft.text.clone(), Mutex::new(reads.take()));
          holds_up = Some(Effect::new(move || {
            if words.with(String::is_empty) {
              return;
            }
            drop(reads.lock().unwrap().take());
            let began = Instant::now();
            while !is_read() {
              assert!(began.elapsed() < PATIENCE, "it is not read");
              thread::sleep(Duration::from_millis(1));
            }
          }));
        }
        Comes::Afterwards => {}
      }
      // The runner answers before the box is drawn, so the words go over in the thread of the window. In that of the runtime
      // what holds them up would hold up the picture as well.
      screen.desk.places.go(Place::Chat(CSV));
      stage.settle();
      screen.open(CSV);
      screen.settle();
      drop(reads);
      let case = format!("{comes:?}, {more:?}");
      screen.until(&case, |screen| pictures(screen).len() == 1);
      assert!(!screen.is_there(BANNER), "{case}");
      assert_eq!(screen.value(TEXT), format!("{REVIEW}{more}"), "{case}");
      assert_eq!(chat.draft.pictures.get_untracked().len(), 1, "{case}");
      drop(holds_up);
    }
  }
}

#[test]
fn later_series_that_has_gone_without_a_window_is_still_being_changed() {
  let mut chat = scene::csv(Far::Fixed);
  let series = nightly(&mut chat);
  let every_hour = times("2026-03-12 15:07", Some(Every::Minutes(60)));
  let hourly = plan(&mut chat, REVIEW, &codex(), every_hour);
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  is_changing(&mut screen, hourly, MORE);
  is_changing(&mut screen, series, MORE);
  closes(screen);
  stage.chat(CSV, |chat| {
    for number in [series, hourly] {
      chat.is_due(number);
      chat.ends(Ended::Done);
    }
  });
  let mut screen = opened(&stage);
  for (says, words) in [("every weekday at 9:00", LOG), ("every hour", REVIEW)] {
    assert!(screen.text(BANNER).contains(says), "{}", screen.text(BANNER));
    assert_eq!(screen.value(TEXT), format!("{words}{MORE}"));
    screen.wait(DOUBLE);
    screen.key("Enter");
    screen.settle();
  }
  assert_eq!(changed(&stage).len(), 2);
}

#[test]
fn later_message_of_the_window_before_goes_only_once_it_is_sure_to_be_planned() {
  let mut chat = scene::csv(Far::Fixed);
  let evening = with_pictures(&mut chat);
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  is_changing(&mut screen, evening, MORE);
  closes(screen);

  let hold = stage.holds(is_hold);
  let mut screen = opened(&stage);
  assert!(screen.is_there(BANNER) && pictures(&screen).is_empty());
  has_rows(&mut screen, &[]);
  screen.wait(DOUBLE);
  screen.write(" All of them.");
  screen.key("Enter");
  screen.settle();
  assert_eq!(changed(&stage), []);
  hold.go();
  screen.until("its pictures are there", |screen| pictures(screen).len() == 2);
  screen.key("Enter");
  let whole = format!("{REVIEW}{MORE} All of them.");
  has_rows(&mut screen, &[&format!("{whole} 2 pictures today at 18:30")]);

  is_changing(&mut screen, evening, MORE);
  closes(screen);
  stage.refuses(is_hold, "The disk is full.");
  let mut screen = opened(&stage);
  screen.awaits("The disk is full.");
  assert!(!screen.is_there(BANNER));
  assert_eq!(screen.value(TEXT), format!("{whole}{MORE}"));
  has_rows(&mut screen, &[&format!("{whole} 2 pictures today at 18:30")]);
}

#[test]
fn later_message_that_begins_with_a_skill_still_does_when_the_window_is_opened_again() {
  // Two can be called the same, so the words alone do not say which one was picked.
  let skill = Command::Skill {
    name: "tidy".to_owned(),
    file: "C:/skills/tidy/SKILL.md".to_owned(),
  };
  let mut chat = scene::csv(Far::Fixed);
  let taken = TakenOut {
    message: Message {
      command: Some(skill.clone()),
      ..message("/tidy the imports")
    },
    with: with(&codex()),
    times: None,
  };
  let planned = chat.is_planned(taken, codex(), times("2026-03-12 18:30", None), None);
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  is_changing(&mut screen, planned, MORE);
  closes(screen);
  let mut screen = opened(&stage);
  assert!(screen.is_there(BANNER));
  screen.wait(DOUBLE);
  screen.key("Enter");
  screen.until("it is changed", |screen| !screen.is_there(BANNER));
  let commands = stage.asked(|ask| match ask {
    Ask::ChangePlanned { message, .. } => Some(message.command.clone()),
    _ => None,
  });
  assert_eq!(commands, [Some(skill)]);
}

#[test]
fn later_message_that_one_window_changes_is_not_changed_in_the_next_one() {
  for more in [MORE, ""] {
    let mut chat = scene::csv(Far::Fixed);
    let evening = in_the_evening(&mut chat);
    let stage = Stage::with(scene::world_with(chat));
    let mut one = opened(&stage);
    is_changing(&mut one, evening, more);
    one.until("it is remembered", |screen| {
      screen.wait(Duration::from_secs(1));
      let kept = stage.world(|world| world.remembered.clone()).unwrap_or_default();
      kept["changing"].to_string().contains(REVIEW)
    });
    let mut two = opened(&stage);
    assert!(!two.is_there(BANNER));
    has_rows(&mut two, &[]);
    let of_the_first = if more.is_empty() {
      String::new()
    } else {
      format!("{REVIEW}{MORE}")
    };
    assert_eq!(two.value(TEXT), of_the_first, "as any draft of it");
    one.wait(DOUBLE);
    one.key("Enter");
    let says = format!("{REVIEW}{more} today at 18:30");
    has_rows(&mut one, &[&says]);
    has_rows(&mut two, &[&says]);
  }
}

#[test]
fn later_message_begins_a_new_chat() {
  let stage = stage_of(Far::Fixed);
  let mut screen = Screen::on(&stage);
  screen.settle();
  screen.click(&format!("project-{FERRY_TIMES}-new-chat"));
  screen.settle();
  writes(&mut screen, LOG);
  opens_the_menu(&mut screen);
  screen.click("message-later-tomorrow");
  has_rows(&mut screen, &[&format!("{LOG} tomorrow at 9:00")]);
  assert_eq!(
    stage.asked(|ask| matches!(ask, Ask::Begin { .. }).then_some(())).len(),
    1
  );
  assert_eq!(plans(&stage).len(), 1);
  assert!(!screen.is_there(STOP));
}

#[test]
fn later_menu_goes_when_the_box_is_emptied() {
  let stage = stage_of(Far::Fixed);
  let mut screen = opened(&stage);
  writes(&mut screen, LOG);
  opens_the_menu(&mut screen);
  shown(&screen).draft.text.set(String::new());
  screen.settle();
  assert!(!screen.is_there(MENU) && !screen.is_there(LATER));
  assert_eq!(screen.focus().as_deref(), Some(TEXT));
  screen.write("Again");
  screen.settle();
  assert!(screen.is_there(LATER) && !screen.is_there(MENU));
}

#[test]
fn later_clock_is_not_there_while_an_earlier_message_is_edited_and_dimmed_without_a_runner() {
  let stage = stage_of(Far::Passed);
  let mut screen = opened(&stage);
  let edit = screen
    .ids("under-")
    .into_iter()
    .rfind(|id| id.ends_with("-edit"))
    .unwrap();
  presses(&mut screen, &edit);
  screen.awaits_id(BANNER);
  screen.settle();
  assert!(!screen.value(TEXT).is_empty() && !screen.is_there(LATER));
  screen.wait(DOUBLE);
  screen.key("Escape");
  writes(&mut screen, LOG);
  stage.reach(Reach::Waits);
  stage.cut();
  screen.settle();
  screen.wait(Duration::from_secs(2));
  screen.settle();
  presses(&mut screen, LATER);
  screen.settle();
  assert!(!screen.is_there(MENU));
}

#[test]
fn later_twenty_messages_scroll_and_the_next_one_is_in_view() {
  let mut chat = scene::csv(Far::Fixed);
  let numbers: Vec<u64> = (0..20)
    .map(|minute| {
      let at = times(&format!("2026-03-12 15:{minute:02}"), None);
      plan(&mut chat, &format!("Number {minute}."), &claude(), at)
    })
    .collect();
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  assert_eq!(rows(&mut screen).len(), 20);
  assert_eq!(screen.bounds("waiting").height, 126.0);
  let (card, first) = (screen.bounds("waiting"), screen.bounds(&row(numbers[0])));
  assert_eq!(first.y, card.y + 4.0);
  screen.scroll("waiting", 9000.0);
  screen.settle();
  let last = row(numbers[19]);
  presses(&mut screen, &format!("{last}-remove"));
  screen.until("it is taken out", |screen| !screen.is_there(&last));
}

#[test]
fn later_rows_say_another_day_at_midnight() {
  let mut chat = scene::csv(Far::Fixed);
  nightly(&mut chat);
  in_the_evening(&mut chat);
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  screen.wait(Duration::from_secs(9 * 3600 + 40 * 60 + 30));
  has_rows(
    &mut screen,
    &[
      &format!("{REVIEW} on 12 March at 18:30"),
      &format!("{LOG} every weekday at 9:00, next today"),
    ],
  );
}

#[test]
fn later_message_can_be_planned_while_an_agent_works_and_stop_is_only_for_the_agent() {
  let stage = stage_of(Far::Delegated);
  let mut screen = opened(&stage);
  shown(&screen).chosen.set(Some(with(&codex())));
  screen.write(REVIEW);
  screen.settle();
  assert!(screen.is_there(STOP) && screen.is_there(LATER));
  screen.leave();
  screen.hover(LATER);
  screen.wait(REST);
  assert!(screen.shows("Send later"));
  let reply = stage.holds_replies(|ask| matches!(ask, Ask::Plan { .. }));
  opens_the_menu(&mut screen);
  screen.click("message-later-tomorrow");
  screen.settle();
  if screen.is_there("message-take-back") {
    presses(&mut screen, "message-take-back");
  }
  reply.go();
  has_rows(&mut screen, &[&format!("{REVIEW} tomorrow at 9:00")]);
  assert!(screen.is_there(STOP), "the agent still works");
  assert_eq!(stage.asked(|ask| matches!(ask, Ask::Stop(_)).then_some(())).len(), 0);
}

#[test]
fn thought_is_absent_while_scheduling_in_an_idle_chat() {
  let stage = stage_of(Far::Passed);
  let mut screen = opened(&stage);
  writes(&mut screen, LOG);
  let reply = stage.holds_replies(|ask| matches!(ask, Ask::Plan { .. }));
  opens_the_menu(&mut screen);
  screen.click("message-later-tomorrow");
  screen.until("the runner has it", |_| plans(&stage).len() == 1);
  screen.wait(Duration::from_secs(4));
  assert!(shown(&screen).sending.get_untracked());
  assert!(!screen.shows("Thinking"));
  reply.go();
  screen.until("scheduled", |s| !shown(s).sending.get_untracked());
  assert!(!screen.shows("Thinking"));
}

#[test]
fn later_message_on_its_way_does_not_keep_stop_from_the_agent() {
  let mut chat = scene::csv(Far::Delegated);
  let evening = in_the_evening(&mut chat);
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  let stopped = |stage: &Stage| stage.asked(|ask| matches!(ask, Ask::Stop(_)).then_some(())).len();
  shown(&screen).chosen.set(Some(with(&codex())));
  shown(&screen).draft.pictures.set(both().into());
  writes(&mut screen, LOG);
  let reply = stage.holds_replies(|ask| matches!(ask, Ask::Plan { .. }));
  opens_the_menu(&mut screen);
  screen.click("message-later-tomorrow");
  screen.until("the runner has it", |_| plans(&stage).len() == 1);
  presses(&mut screen, STOP);
  screen.until("the agent is stopped", |screen| !screen.is_there(STOP));
  assert_eq!(stopped(&stage), 1);
  reply.go();
  let evening_says = format!("{REVIEW} today at 18:30");
  let planned = format!("{LOG} 2 pictures tomorrow at 9:00");
  has_rows(&mut screen, &[&evening_says, &planned]);
  assert_eq!(screen.value(TEXT), "");

  let mut chat = scene::csv(Far::Delegated);
  in_the_evening(&mut chat);
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  presses(&mut screen, &format!("{}-change", row(evening)));
  screen.awaits_id(BANNER);
  let reply = stage.holds_replies(|ask| matches!(ask, Ask::ChangePlanned { .. }));
  screen.wait(DOUBLE);
  screen.write("Look well. ");
  screen.key("Enter");
  screen.until("the runner has it", |_| changed(&stage).len() == 1);
  presses(&mut screen, STOP);
  screen.until("the agent is stopped", |_| stopped(&stage) == 1);
  reply.go();
  screen.until("it is planned", |screen| !screen.is_there(BANNER));
  assert_eq!(rows(&mut screen).len(), 1);
  assert_eq!(stopped(&stage), 1);
}

#[test]
fn later_message_whose_picture_is_still_read_does_not_keep_stop_from_the_agent() {
  let stage = stage_of(Far::Delegated);
  let mut screen = opened(&stage);
  let read = Read {
    pictures: vec![scene::attached()],
    ..Read::default()
  };
  let reads = looks_up_slowly(&screen, 1, read);
  writes(&mut screen, LOG);
  opens_the_menu(&mut screen);
  screen.click("message-later-tomorrow");
  screen.settle();
  presses(&mut screen, STOP);
  screen.until("the agent is stopped", |_| {
    !stage.asked(|ask| matches!(ask, Ask::Stop(_)).then_some(())).is_empty()
  });
  assert!(plans(&stage).is_empty());
  drop(reads);
  has_rows(&mut screen, &[&format!("{LOG} 1 picture tomorrow at 9:00")]);
}

#[test]
fn later_chat_has_a_clock_in_the_sidebar_as_long_as_something_is_planned() {
  let mut chat = scene::csv(Far::Fixed);
  nightly(&mut chat);
  let evening = in_the_evening(&mut chat);
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  let clock = format!("chat-{CSV}-next");
  assert_eq!(screen.label(&clock), "Next message today at 18:30");
  assert!(!screen.is_there(&format!("chat-{ROUTES}-next")));
  screen.leave();
  screen.picture("sidebar-planned");
  presses(&mut screen, &format!("{}-remove", row(evening)));
  screen.until("the next one is told", |screen| {
    screen.label(&clock) == "Next message tomorrow at 9:00"
  });
  let series = screen
    .ids("waiting-")
    .into_iter()
    .find(|id| id.ends_with("-remove"))
    .unwrap();
  presses(&mut screen, &series);
  screen.until("none is left", |screen| !screen.is_there(&clock));
}

#[test]
fn later_message_that_was_missed_marks_its_chat_until_somebody_has_looked() {
  let mut chat = scene::csv(Far::Fixed);
  let today = plan(&mut chat, REVIEW, &codex(), times("2026-03-12 14:30", None));
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  screen.open(ROUTES);
  screen.settle();
  let row = format!("chat-{CSV}");
  assert_eq!(mark(&mut screen, &row), None);
  screen.wait(Duration::from_secs(600));
  stage.chat(CSV, |chat| chat.is_missed(today));
  screen.until("it is told", |screen| mark(screen, &row) == Some(Mark::Needs));
  assert!(!screen.is_there(&format!("{row}-next")));
  screen.desk.places.in_front().set(false);
  screen.open(CSV);
  screen.settle();
  assert_eq!(mark(&mut screen, &row), Some(Mark::Needs), "nobody sees the window");
  screen.desk.places.in_front().set(true);
  screen.settle();
  assert_eq!(mark(&mut screen, &row), None);
  screen.open(ROUTES);
  screen.settle();
  assert_eq!(mark(&mut screen, &row), None);
  stage.block_on(screen.desk.known.leave());
  drop(screen);

  stage.change(|world| world.seen = None);
  let mut screen = Screen::on(&stage);
  screen.settle();
  assert_eq!(mark(&mut screen, &row), None, "also after the next start");
}

#[test]
fn later_step_of_an_agent_says_another_day_at_midnight() {
  let mut chat = scene::csv(Far::Passed);
  let arguments = json!({"action": "plan", "message": LOG, "at": "09:00"});
  let answer =
    "Planned with the number 7: it goes on Friday, 13 March 2026, 09:00. It is Thursday, 12 March 2026, 14:20 now.";
  chat.begins(&claude());
  chat.uses("later", "schedule", arguments, answer);
  chat.ends(Ended::Done);
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  let step = |screen: &Screen<'_>| {
    let mut steps = screen.ids("step-").into_iter();
    steps.find(|id| screen.text(id).contains("Planned"))
  };
  let id = step(&screen).unwrap();
  assert_eq!(screen.label(&id), "Planned a message to go tomorrow at 9:00");
  screen.click(&id);
  screen.settle();
  assert!(screen.shows(LOG));
  for (hours, when) in [(10, "today at 9:00"), (24, "on 13 March at 9:00")] {
    screen.wait(Duration::from_secs(hours * 3600));
    assert_eq!(screen.label(&id), format!("Planned a message to go {when}"));
  }
}

#[test]
fn later_rows_are_of_their_own_chat() {
  let mut chat = scene::csv(Far::Fixed);
  nightly(&mut chat);
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  assert_eq!(rows(&mut screen).len(), 1);
  for other in [ROUTES, PARSER] {
    screen.open(other);
    assert_eq!(rows(&mut screen).len(), 0);
  }
}

const LONG: &str = "Look whether the new files are there, and if one is missing, find out from the log of the nightly import \
                    why. Change nothing, and write what you found into notes/import.md.";

fn said_by_an_agent() -> (Conversation, [u64; 2]) {
  let mut chat = scene::csv(Far::Fixed);
  chat.wait(60);
  let third = chat.has_planned_by_itself(What::Said(LONG.to_owned()), "Codex", Some((3, 6)));
  chat.begins(&codex());
  chat.text("All of them are there.");
  let meanwhile = chat.has_planned_by_itself(What::SaidMeanwhile(FILES.to_owned()), "Claude Code", None);
  chat.text("Still all of them.");
  chat.ends(Ended::Done);
  chat.ends_at(scene::now());
  (chat, [third, meanwhile])
}

fn acts(screen: &Screen<'_>, number: u64) -> Vec<String> {
  let under = format!("under-{number}-");
  let own = screen.ids(&under).into_iter();
  let acts = own.filter_map(|id| id.strip_prefix(&under).map(str::to_owned));
  acts
    .filter(|act| ["copy", "fork", "back", "edit"].contains(&act.as_str()))
    .collect()
}

#[test]
fn later_message_that_an_agent_has_planned_is_a_line_and_not_a_bubble() {
  let (chat, [third, meanwhile]) = said_by_an_agent();
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  let line = |number| format!("own-message-{number}-line");
  for (number, says) in [
    (third, format!("{LONG} · planned by Codex, 3 of 6")),
    (meanwhile, format!("{FILES} · planned by Claude Code")),
  ] {
    assert_eq!(screen.label(&line(number)), says);
    assert!(
      !screen.is_there(&format!("message-{number}")),
      "it is no word of the person"
    );
  }
  assert_eq!(acts(&screen, third), ["copy", "fork", "back"]);
  assert_eq!(acts(&screen, meanwhile), ["copy"]);
  let words = format!("own-message-{third}-words");
  assert!(!screen.is_there(&words));
  presses(&mut screen, &line(third));
  screen.settle();
  assert!(screen.text(&words).contains("notes/import.md"));
  screen.leave();
  screen.picture("own-message");

  screen.open(ROUTES);
  screen.open(CSV);
  screen.settle();
  assert!(screen.is_there(&words), "it is as it was left");
  presses(&mut screen, &format!("under-{third}-copy"));
  assert_eq!(screen.copied(), Some(format!("Planned by Codex: {LONG}")));
  presses(&mut screen, &line(third));
  screen.settle();
  assert!(!screen.is_there(&words));
}

#[track_caller]
fn room_above(screen: &mut Screen<'_>, line: &str) -> f32 {
  let top = screen.bounds(line).y;
  let ids: Vec<String> = ["step-", "reply-"].iter().flat_map(|begin| screen.ids(begin)).collect();
  let ends = ids.iter().map(|id| {
    let own = screen.bounds(id);
    own.y + own.height
  });
  let last = ends.filter(|end| *end <= top).max_by(f32::total_cmp);
  top - last.expect("something stands above it")
}

fn with_turns(turns: u32) -> Conversation {
  let mut chat = scene::csv(Far::Fixed);
  for turn in 1..=turns {
    chat.said(&format!("Question {turn}"));
    chat.begins(&claude());
    chat.text(&format!("Answer {turn}"));
    chat.ends(Ended::Done);
  }
  chat
}

type Joins = fn(&mut Conversation) -> String;

fn comes_planned(chat: &mut Conversation) -> String {
  let number = chat.has_planned_by_itself(What::SaidMeanwhile(FILES.to_owned()), "Claude Code", None);
  format!("own-message-{number}-line")
}

fn comes_from_the_person(chat: &mut Conversation) -> String {
  format!("message-{}", chat.add(What::SaidMeanwhile(FILES.to_owned())))
}

fn comes_from_a_task(chat: &mut Conversation) -> String {
  chat.untold.clear();
  let number = chat.add(What::WokenMeanwhile(vec![tests_failed().into()]));
  format!("woken-{number}-0-line")
}

fn comes_untold(chat: &mut Conversation) -> String {
  chat.untold = vec![untold(70, tests_failed(), None)];
  "woken-70-untold-0-line".to_owned()
}

/// Mail that nothing holds stands above the message box until it is told.
fn held_mail() -> Untold {
  Untold {
    number: 70,
    of: of_the_parser(FILES).into(),
    by: claude(),
    held: Some(Held::UntilAWord),
  }
}

fn comes_as_mail(chat: &mut Conversation, mail: Mail) -> String {
  chat.untold.clear();
  format!("woken-{}-0", chat.add(What::WokenMeanwhile(vec![mail.into()])))
}

fn comes_from_another_chat(chat: &mut Conversation) -> String {
  comes_as_mail(chat, of_the_parser(FILES))
}

fn comes_from_a_helper(chat: &mut Conversation) -> String {
  comes_as_mail(chat, of_docs(FILES))
}

#[test]
fn later_message_in_a_turn_stands_as_close_to_what_is_above_as_two_steps() {
  let (chat, [third, meanwhile]) = said_by_an_agent();
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  assert_eq!(
    room_above(&mut screen, &format!("own-message-{meanwhile}-line")),
    BETWEEN_PARTS
  );
  let begins = format!("own-message-{third}-line");
  assert_eq!(
    room_above(&mut screen, &begins),
    BETWEEN_BLOCKS,
    "the row of the reply is there"
  );

  let mut chat = scene::csv(Far::Fixed);
  chat.said("Look at all of them.");
  chat.begins(&claude());
  chat.text("I look at the files.");
  let task = comes_from_a_task(&mut chat);
  chat.text("One test fails.");
  let own = comes_from_the_person(&mut chat);
  chat.text("They are there.");
  let of_a_chat = comes_from_another_chat(&mut chat);
  chat.text("I tell the other chat.");
  let of_a_helper = comes_from_a_helper(&mut chat);
  chat.text("The helper is right.");
  chat.ends(Ended::Done);
  let number = chat.add(What::Woken(vec![tests_failed().into()]));
  let begins = format!("woken-{number}-0-line");
  chat.begins(&claude());
  chat.text("It fails again.");
  chat.ends(Ended::Done);
  let number = chat.add(What::Woken(vec![of_the_parser(FILES).into()]));
  let begins_with_mail = format!("woken-{number}-0");
  chat.begins(&claude());
  chat.text("They are still there.");
  chat.ends(Ended::Done);
  chat.ends_at(scene::now());
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  screen.leave();
  screen.picture("in-a-turn");
  let in_the_turn = [task, own, of_a_chat, of_a_helper].map(|line| room_above(&mut screen, &line));
  assert_eq!(in_the_turn, [BETWEEN_PARTS; 4]);
  let at_its_begin = [begins, begins_with_mail].map(|line| room_above(&mut screen, &line));
  assert_eq!(at_its_begin, [BETWEEN_BLOCKS; 2]);
}

#[test]
fn later_messages_in_a_turn_keep_their_space_to_each_other() {
  let mut chat = scene::csv(Far::Fixed);
  chat.said("Look at all of them.");
  chat.begins(&claude());
  chat.text("I look at the files.");
  let kinds: [Joins; 8] = [
    comes_from_a_task,
    comes_from_a_task,
    comes_from_the_person,
    comes_from_the_person,
    comes_from_a_task,
    comes_from_another_chat,
    comes_from_a_helper,
    comes_from_a_task,
  ];
  let lines = kinds.map(|comes| comes(&mut chat));
  chat.text("They are there.");
  chat.ends_at(scene::now());
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  screen.leave();
  screen.picture("in-a-turn-in-a-row");
  let bounds = lines.map(|line| screen.bounds(&line));
  let rooms: Vec<f32> = bounds
    .windows(2)
    .map(|two| two[1].y - two[0].y - two[0].height)
    .collect();
  assert_eq!(rooms[0], 8.0);
  assert_eq!(rooms[1..], [BETWEEN_BLOCKS; 6]);
}

#[test]
fn later_message_in_a_turn_moves_nothing_when_it_comes_and_when_the_agent_goes_on() {
  let looks: fn(&mut Conversation) = |chat| chat.uses("look", "run_command", json!({"command": "ls"}), "import.csv");
  let says: fn(&mut Conversation) = |chat| chat.text("I look at the files.");
  let (step, text) = (("a step", looks), ("a text", says));
  let cases: [(&str, _, &[Joins]); 10] = [
    ("a planned message", step, &[comes_planned]),
    ("a planned message", text, &[comes_planned]),
    ("a message of the person", step, &[comes_from_the_person]),
    ("a message of the person", text, &[comes_from_the_person]),
    ("a task", step, &[comes_from_a_task]),
    ("a task", text, &[comes_untold, comes_from_a_task]),
    ("a message of a chat", step, &[comes_from_another_chat]),
    ("a message of a chat", text, &[comes_from_another_chat]),
    ("a message of a helper", step, &[comes_from_a_helper]),
    ("a message of a helper", text, &[comes_from_a_helper]),
  ];
  for (what, (above, does), comes) in cases {
    let mut chat = with_turns(10);
    chat.said("Look at all of them.");
    chat.begins(&claude());
    does(&mut chat);
    chat.ends_at(scene::now());
    let stage = Stage::with(scene::world_with(chat));
    let mut screen = opened(&stage);
    screen.hold_still();
    let work = ("at-work", screen.bounds("at-work").y);
    let changes = |screen: &mut Screen<'_>, does: &dyn Fn(&mut Conversation)| {
      stage.chat(CSV, does);
      stage.backstage.settle();
      screen.turn();
      screen.after(Duration::ZERO);
    };
    let stays = |screen: &mut Screen<'_>, line: &str, (id, y): (&str, f32), when: &str| {
      for moment in [MOMENT; 10].into_iter().chain([REST]) {
        assert_eq!(room_above(screen, line), BETWEEN_PARTS, "{what} below {above}, {when}");
        assert_eq!(screen.bounds(id).y, y, "{id} with {what} below {above}, {when}");
        screen.after(moment);
      }
      assert_eq!(room_above(screen, line), BETWEEN_PARTS, "{what} below {above}, {when}");
      assert_eq!(screen.bounds(id).y, y, "{id} with {what} below {above}, {when}");
    };

    let came = Mutex::new(String::new());
    for comes in comes {
      changes(&mut screen, &|chat| *came.lock().unwrap() = comes(chat));
      stays(&mut screen, &came.lock().unwrap(), work, "when it comes");
    }
    let line = came.into_inner().unwrap();
    changes(&mut screen, &|chat| chat.text("They are there."));
    stays(&mut screen, &line, work, "when the agent goes on");
    let stood = screen.bounds(&line).y;
    changes(&mut screen, &|chat| {
      chat.ends(Ended::Done);
      chat.ends_at(scene::now());
    });
    stays(&mut screen, &line, (&line, stood), "when the turn ends");

    let mut again = opened(&stage);
    assert_eq!(
      room_above(&mut again, &line),
      BETWEEN_PARTS,
      "{what} below {above}, opened anew"
    );
    again.leave();
    again.picture(&format!("{what} below {above}").replace(' ', "-"));
  }
}

#[test]
fn later_what_waits_to_be_told_leaves_no_jump_when_it_is_told_and_when_the_turn_ends() {
  let is_told: fn(&mut Conversation) = |chat| {
    comes_from_a_task(chat);
  };
  let ends: fn(&mut Conversation) = |chat| {
    chat.ends(Ended::Done);
    chat.ends_at(scene::now());
  };
  let ends_and_begins: fn(&mut Conversation) = |chat| {
    chat.ends(Ended::Done);
    chat.untold.clear();
    chat.add(What::Woken(vec![tests_failed().into()]));
    chat.begins(&claude());
    chat.ends_at(scene::now());
  };
  let mail_is_told: fn(&mut Conversation) = |chat| {
    comes_from_another_chat(chat);
  };
  let ends_and_begins_with_mail: fn(&mut Conversation) = |chat| {
    chat.ends(Ended::Done);
    chat.untold.clear();
    chat.add(What::Woken(vec![of_the_parser(FILES).into()]));
    chat.begins(&claude());
    chat.ends_at(scene::now());
  };
  let task = || untold(70, tests_failed(), None);
  let (near, apart) = (BETWEEN_PARTS, BETWEEN_BLOCKS);
  for (what, waits, of, then, before, after) in [
    ("told in the turn", task(), claude(), is_told, near, near),
    ("its agent is told next", task(), claude(), ends_and_begins, near, apart),
    ("nobody is told", task(), claude(), ends, near, apart),
    ("of another agent", task(), codex(), ends, apart, apart),
    (
      "mail, told in the turn",
      held_mail(),
      claude(),
      mail_is_told,
      near,
      near,
    ),
    (
      "mail, its agent is told next",
      held_mail(),
      claude(),
      ends_and_begins_with_mail,
      near,
      apart,
    ),
    ("mail, nobody is told", held_mail(), claude(), ends, near, apart),
    ("mail, of another agent", held_mail(), codex(), ends, apart, apart),
  ] {
    let mut chat = scene::csv(Far::Fixed);
    chat.said("Look at all of them.");
    chat.begins(&claude());
    chat.text("I look at the files.");
    chat.untold = vec![Untold { by: of, ..waits }];
    chat.ends_at(scene::now());
    let stage = Stage::with(scene::world_with(chat));
    let mut screen = opened(&stage);
    screen.hold_still();
    let line = |screen: &Screen<'_>| {
      let mut ids = screen.ids("woken-").into_iter();
      ids
        .rfind(|id| id.ends_with("-line") || id.ends_with("-0"))
        .expect("its line is there")
    };
    let own = line(&screen);
    let stood = screen.bounds(&own).y;
    assert_eq!(room_above(&mut screen, &own), before, "{what}, before");

    stage.chat(CSV, then);
    stage.backstage.settle();
    screen.turn();
    screen.after(Duration::ZERO);
    let own = line(&screen);
    let mut room = room_above(&mut screen, &own);
    assert_eq!(room, before, "{what}, in the first frame");
    for _ in 0..10 {
      screen.after(MOMENT);
      let now = room_above(&mut screen, &own);
      assert!((room..=after).contains(&now), "{what}: from {room} to {now}");
      assert!(
        now - room < (apart - near) / 2.0,
        "{what}: from {room} to {now} at once"
      );
      room = now;
    }
    screen.after(REST);
    assert_eq!(room_above(&mut screen, &own), after, "{what}, at the end");
    if before == after && before == near {
      assert_eq!(screen.bounds(&own).y, stood, "{what}");
    }
  }
}

#[test]
fn later_what_waits_to_be_told_moves_nothing_below_it() {
  let plans: fn(&mut Conversation) = |chat| {
    let steps = json!([{ "step": "Find the files", "status": "in_progress" }]);
    chat.uses("plan", "update_plan", json!({ "plan": steps }), "Done.");
  };
  let thinks: fn(&mut Conversation) = |chat| {
    chat.step(Step::Thought("A clue says that a row is lost.\n".repeat(3)));
  };
  let task = || untold(70, tests_failed(), None);
  let cases: [(&str, &str, _, _, _, Option<Joins>); 5] = [
    ("a plan", "plan-", plans, task(), claude(), Some(comes_from_a_task)),
    ("a plan", "plan-", plans, task(), codex(), None),
    // They are over once something is told.
    ("open thoughts", "-words-0", thinks, task(), claude(), None),
    (
      "a plan below mail",
      "plan-",
      plans,
      held_mail(),
      claude(),
      Some(comes_from_another_chat),
    ),
    ("a plan below mail", "plan-", plans, held_mail(), codex(), None),
  ];
  for (what, part, does, waits, of, is_told) in cases {
    let what = format!("{what}, of {}", of.agent);
    let is_held = waits.held.is_some();
    let mut chat = with_turns(10);
    chat.said("Look at all of them.");
    chat.begins(&claude());
    chat.text("I look at the files.");
    does(&mut chat);
    chat.ends_at(scene::now());
    let stage = Stage::with(scene::world_with(chat));
    let mut screen = opened(&stage);
    screen.hold_still();
    let below = screen
      .ids("")
      .into_iter()
      .find(|id| id.contains(part))
      .expect("it stands below");
    let stand = |screen: &mut Screen<'_>| [&*below, "at-work"].map(|id| screen.bounds(id).y);
    let stood = stand(&mut screen);
    let changes = |screen: &mut Screen<'_>, does: &dyn Fn(&mut Conversation)| {
      stage.chat(CSV, does);
      stage.backstage.settle();
      screen.turn();
      screen.after(Duration::ZERO);
      for _ in 0..10 {
        assert_eq!(stand(screen), stood, "{what}");
        screen.after(MOMENT);
      }
    };
    changes(&mut screen, &|chat| {
      chat.untold = vec![Untold {
        by: of.clone(),
        ..waits.clone()
      }];
    });
    let line = match is_held {
      true => "woken-70-untold-0",
      false => "woken-70-untold-0-line",
    };
    let at = screen.bounds(line).y;
    assert!(at < stood[0], "{what}");
    if let Some(is_told) = is_told {
      let told = Mutex::new(String::new());
      changes(&mut screen, &|chat| *told.lock().unwrap() = is_told(chat));
      let told = told.into_inner().unwrap();
      if !is_held {
        assert_eq!(screen.bounds(&told).y, at, "{what}, once it is told");
      }
      assert_eq!(room_above(&mut screen, &told), BETWEEN_PARTS, "{what}");
    }
  }
}

#[test]
fn later_mail_in_a_turn_moves_no_plan_card() {
  let kinds: [(&str, Joins); 2] = [("a chat", comes_from_another_chat), ("a helper", comes_from_a_helper)];
  for (of, comes) in kinds {
    let mut chat = with_turns(10);
    chat.said("Look at all of them.");
    chat.begins(&claude());
    chat.text("I look at the files.");
    let steps = json!([{ "step": "Find the files", "status": "in_progress" }]);
    chat.uses("plan", "update_plan", json!({ "plan": steps }), "Done.");
    chat.ends_at(scene::now());
    let stage = Stage::with(scene::world_with(chat));
    let mut screen = opened(&stage);
    screen.hold_still();
    let plan = screen.ids("plan-").into_iter().next().expect("the plan is there");
    let stand = |screen: &mut Screen<'_>| [&*plan, "at-work"].map(|id| screen.bounds(id).y);
    let stood = stand(&mut screen);
    let changes = |screen: &mut Screen<'_>, does: &dyn Fn(&mut Conversation)| {
      stage.chat(CSV, does);
      stage.backstage.settle();
      screen.turn();
      screen.after(Duration::ZERO);
    };
    let came = Mutex::new(String::new());
    changes(&mut screen, &|chat| *came.lock().unwrap() = comes(chat));
    let line = came.into_inner().unwrap();
    let stays = |screen: &mut Screen<'_>, when: &str| {
      for moment in [MOMENT; 10].into_iter().chain([REST]) {
        assert_eq!(stand(screen), stood, "mail of {of}, {when}");
        assert_eq!(room_above(screen, &line), BETWEEN_PARTS, "mail of {of}, {when}");
        screen.after(moment);
      }
    };
    stays(&mut screen, "when it comes");
    changes(&mut screen, &|chat| chat.text("They are there."));
    stays(&mut screen, "when the agent goes on");
    changes(&mut screen, &|chat| {
      chat.ends(Ended::Done);
      chat.ends_at(scene::now());
    });
    // The line of the plan opens between the text and the mail.
    let mut room = BETWEEN_PARTS;
    for moment in [MOMENT; 10].into_iter().chain([REST]) {
      let now = room_above(&mut screen, &line);
      assert!(now >= room, "mail of {of}, when the turn ends: from {room} to {now}");
      room = now;
      screen.after(moment);
    }
    let (plan, mail) = (screen.bounds(&plan), screen.bounds(&line));
    assert_eq!(mail.y - plan.y - plan.height, BETWEEN_PARTS, "mail of {of}, at the end");
  }
}

#[test]
fn later_row_of_a_reply_opens_only_once_above_what_was_told_later() {
  let mut chat = with_turns(30);
  chat.untold = vec![untold(70, tests_failed(), None)];
  chat.ends_at(scene::now());
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  let told = Mutex::new(0);
  stage.chat(CSV, |chat| {
    chat.untold.clear();
    *told.lock().unwrap() = chat.add(What::Woken(vec![tests_failed().into()]));
    chat.begins(&claude());
    chat.text("One test fails.");
  });
  screen.settle();
  let line = format!("woken-{}-0-line", told.into_inner().unwrap());
  assert_eq!(room_above(&mut screen, &line), BETWEEN_BLOCKS);
  screen.scroll("lines", -3000.0);
  screen.settle();
  assert!(!screen.is_there(&line), "it is no longer built");
  screen.hold_still();
  screen.scroll("lines", 9000.0);
  for _ in 0..10 {
    assert_eq!(room_above(&mut screen, &line), BETWEEN_BLOCKS);
    screen.after(MOMENT);
  }
}

#[test]
fn later_message_of_an_agent_brings_nothing_into_the_box() {
  let draft = "Also the night bus";
  let (chat, [third, _]) = said_by_an_agent();
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  writes(&mut screen, draft);
  presses(&mut screen, &format!("under-{third}-back"));
  screen.awaits_id("go-back");
  screen.awaits("Codex has planned it, so nothing of it is put into the message box.");
  presses(&mut screen, "go-back");
  screen.until("it has gone back", |screen| !screen.is_there("go-back"));
  screen.settle();
  assert!(!screen.is_there(&format!("own-message-{third}-line")));
  assert_eq!(screen.value(TEXT), draft);

  let (chat, [third, _]) = said_by_an_agent();
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  presses(&mut screen, &format!("under-{third}-fork"));
  screen.until("another chat is shown", |screen| {
    shown(screen).number.get_untracked().is_some_and(|shown| shown != CSV)
  });
  screen.settle();
  assert_eq!(screen.value(TEXT), "");
}

#[test]
fn later_series_says_what_repeats_where_there_is_no_room_for_more() {
  let mut chat = scene::csv(Far::Fixed);
  let series = nightly(&mut chat);
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  let whole = "every weekday at 9:00, next tomorrow";
  has_rows(&mut screen, &[&format!("{LOG} {whole}")]);
  screen.resize(480, 700);
  screen.settle();
  has_rows(&mut screen, &[&format!("{LOG} every weekday at 9:00")]);
  let painted = |screen: &Screen<'_>, says: &str| {
    screen.painted().into_iter().any(|quad| match quad.content {
      QuadContent::Text { text, .. } => text == says,
      _ => false,
    })
  };
  assert!(painted(&screen, "every weekday at 9:00"), "it is not cut");
  let (row, own) = (row(series), screen.bounds(&row(series)));
  let arrow = screen.bounds(&format!("{row}-send"));
  screen.hover_at(arrow.x - 20.0, own.center().1);
  screen.wait(REST);
  assert!(screen.shows(whole));
  screen.leave();
  screen.picture("planned-narrow");
  screen.resize(1280, 800);
  screen.settle();
  has_rows(&mut screen, &[&format!("{LOG} {whole}")]);
}

#[test]
fn later_ctrl_enter_in_the_empty_box_passes_over_what_was_missed() {
  let mut chat = scene::csv(Far::Delegated);
  let missed = plan(&mut chat, REVIEW, &codex(), times("2026-03-06 18:30", None));
  chat.is_missed(missed);
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  let says_missed = format!("{REVIEW} was for Friday at 18:30, {NOT_SENT}");
  shown(&screen).chosen.set(Some(with(&claude())));
  writes(&mut screen, FILES);
  screen.key("Enter");
  let says_files = format!("{FILES} when Claude Code is done");
  has_rows(&mut screen, &[&says_missed, &says_files]);
  stage.chat(CSV, |chat| chat.ends(Ended::Stopped));
  has_rows(&mut screen, &[&says_missed, &format!("{FILES} {NOT_SENT}")]);
  let labels: Vec<String> = screen
    .ids("waiting-")
    .into_iter()
    .filter(|id| id.ends_with("-send"))
    .collect();
  let labels: Vec<String> = labels.iter().map(|id| screen.label(id)).collect();
  assert_eq!(labels[0], format!("Send the message now: {REVIEW}"));
  assert!(labels[1].starts_with("Send the message now, "));
  screen.key("Ctrl+Enter");
  has_rows(&mut screen, &[&says_missed]);
  screen.wait(Duration::from_secs(1));
  let error = "The disk is full.";
  shown(&screen).refused.set(Some(refusal(error).into()));
  screen.awaits(error);
  screen.key("Ctrl+Enter");
  screen.settle();
  has_rows(&mut screen, &[&says_missed]);
  assert!(screen.shows(error), "nothing has happened");
  let sent = stage.asked(|ask| matches!(ask, Ask::SendFirst { .. }).then_some(()));
  assert_eq!(sent.len(), 2);
}

#[test]
fn later_ctrl_enter_is_not_named_at_what_was_planned_and_sent_by_hand() {
  let mut chat = scene::csv(Far::Delegated);
  let planned = in_the_evening(&mut chat);
  chat.sends_planned_now(planned);
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  has_rows(&mut screen, &[&format!("{REVIEW} when Claude Code is done")]);
  shown(&screen).chosen.set(Some(with(&claude())));
  writes(&mut screen, FILES);
  screen.key("Enter");
  stage.chat(CSV, |chat| chat.ends(Ended::Stopped));
  let says_review = format!("{REVIEW} {NOT_SENT}");
  has_rows(&mut screen, &[&says_review, &format!("{FILES} {NOT_SENT}")]);
  let arrows = screen.ids("waiting-").into_iter().filter(|id| id.ends_with("-send"));
  let arrows: Vec<String> = arrows.collect();
  let has_key = arrows
    .iter()
    .map(|id| screen.label(id).starts_with("Send the message now, "));
  assert_eq!(has_key.collect::<Vec<_>>(), [false, true]);
  screen.key("Ctrl+Enter");
  has_rows(&mut screen, &[&says_review]);
}
