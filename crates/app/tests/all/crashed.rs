use std::path::Path;

use simpleharness::place::{Page, Place};
use simpleharness_link::crash::{Broke, Crash};
use simpleharness_link::fault::{Program, report};
use simpleharness_link::messages::Ask;
#[cfg(windows)]
use simpleharness_link::settings::{Change, CrashReports};
use tempfile::TempDir;

use crate::support::scene::CSV;
use crate::support::screen::Screen;
use crate::support::stage::{Reach, Stage};

const SAYS: &str = "simpleharness crashed last time. What happened is in faults.txt, in its data folder.";

fn breaks(folder: &Path) {
  report(folder, Program::Window, None).unwrap();
}

fn starts<'s>(stage: &'s Stage, folder: &TempDir) -> Screen<'s> {
  let mut screen = Screen::on(stage);
  screen.desk.faults.look_in(folder.path());
  screen.settle();
  screen
}

#[test]
fn crashed_is_said_at_each_start_until_it_is_closed_and_then_after_a_new_fault() {
  let (stage, folder) = (Stage::drawn(), tempfile::tempdir().unwrap());
  assert!(!starts(&stage, &folder).is_there("crashed-close"));

  breaks(folder.path());
  for _ in 0..2 {
    assert!(starts(&stage, &folder).shows(SAYS));
  }
  let mut screen = starts(&stage, &folder);
  let to_the_box = screen.desk.places.message_box().get_untracked();
  screen.click("crashed-close");
  screen.settle();
  assert!(!screen.shows(SAYS));
  assert_ne!(screen.desk.places.message_box().get_untracked(), to_the_box);
  assert!(!starts(&stage, &folder).shows(SAYS));

  breaks(folder.path());
  assert!(starts(&stage, &folder).shows(SAYS));
}

#[test]
fn crashed_stands_where_the_runner_is_said_to_be_gone() {
  let (stage, folder) = (Stage::drawn(), tempfile::tempdir().unwrap());
  breaks(folder.path());
  let mut screen = starts(&stage, &folder);
  screen.picture("crashed-new-chat");
  screen.open(CSV);
  screen.settle();
  assert!(screen.shows(SAYS));
  let (card, message) = (screen.bounds("crashed-close"), screen.bounds("message-text"));
  assert!(card.y + card.height <= message.y);
  screen.picture("crashed-chat");
  screen.desk.places.go(Place::Settings(Page::General));
  screen.settle();
  assert!(screen.shows(SAYS) && screen.bounds("line-below").height > 0.0);
  screen.picture("crashed-settings");
}

#[test]
fn crashed_stands_above_the_reason_when_the_runner_does_not_start_either() {
  let (stage, folder) = (Stage::drawn(), tempfile::tempdir().unwrap());
  breaks(folder.path());
  stage.reach(Reach::Fails("Access is denied. (os error 5)".to_owned()));
  let mut screen = starts(&stage, &folder);
  screen.awaits("Access is denied. (os error 5)");
  assert!(screen.shows(SAYS));
  let (card, reason) = (screen.bounds("crashed-close"), screen.bounds("runner-try-again"));
  assert!(card.y + card.height <= reason.y);
  screen.picture("crashed-without-a-runner");
}

fn crash() -> Box<Crash> {
  Box::new(Crash {
    number: "a446c9e83f3745a99e59d0ca2c5012ce".to_owned(),
    program: "simpleharness".to_owned(),
    version: "1.0.0".to_owned(),
    arch: "x86_64".to_owned(),
    build: Some("63899386-2a1c-1dcb-4c4c-44205044422e-1".to_owned()),
    system: "Windows 11, 26300".to_owned(),
    when: 1_798_639_920_987,
    broke: Broke::At("app/src/story/lines.rs:240".to_owned()),
    way: vec![0x1a2f40, 0x1a2b11, 0x0f9e02, 0x0f9c7d, 0x0c4410],
  })
}

fn asks(stage: &Stage) -> Vec<(bool, bool)> {
  stage.asked(|ask| match ask {
    Ask::SendCrash { always, .. } => Some((true, *always)),
    Ask::ForgetCrash(_) => Some((false, false)),
    _ => None,
  })
}

#[test]
fn crash_report_takes_the_place_of_the_line_and_shows_all_that_is_sent() {
  let (stage, folder) = (Stage::drawn(), tempfile::tempdir().unwrap());
  breaks(folder.path());
  stage.change(|world| world.crash = Some(crash()));
  let mut screen = starts(&stage, &folder);
  assert!(screen.is_there("crash-report") && !screen.shows(SAYS));
  assert!(!screen.is_there("crash-facts"));
  screen.picture("crash-report");
  screen.click("crash-what");
  screen.settle();
  for fact in [
    "1.0.0",
    "63899386",
    "26300",
    "2026-12-30 14:12:00 UTC",
    "lines.rs:240",
    "0x1a2f40",
    "a446c9e8",
    "your internet address without its end",
  ] {
    assert!(screen.shows(fact), "{fact}");
  }
  screen.picture("crash-report-opened");
  assert!(asks(&stage).is_empty());

  screen.click("crash-forget");
  screen.settle();
  assert_eq!(asks(&stage), [(false, false)]);
  assert!(!screen.is_there("crash-report") && !screen.shows(SAYS));
  assert!(!starts(&stage, &folder).shows(SAYS));
}

#[test]
fn crash_report_is_sent_with_the_choice_for_the_next_ones() {
  let (stage, folder) = (Stage::drawn(), tempfile::tempdir().unwrap());
  stage.change(|world| world.crash = Some(crash()));
  let mut screen = starts(&stage, &folder);
  screen.click("crash-always");
  screen.click("crash-send");
  screen.settle();
  assert_eq!(asks(&stage), [(true, true)]);
  let sent = stage.asked(|ask| match ask {
    Ask::SendCrash { crash, .. } => Some(crash.clone()),
    _ => None,
  });
  assert_eq!(sent, [crash()]);
  assert!(!screen.is_there("crash-report"));
}

#[test]
fn crash_report_that_could_not_be_sent_says_so_and_stays() {
  const REFUSED: &str = "The report could not be sent now. Try again later.";
  let (stage, folder) = (Stage::drawn(), tempfile::tempdir().unwrap());
  stage.change(|world| world.crash = Some(crash()));
  stage.refuses(|ask| matches!(ask, Ask::SendCrash { .. }), REFUSED);
  let mut screen = starts(&stage, &folder);
  screen.click("crash-send");
  screen.awaits(REFUSED);
  assert!(screen.is_there("crash-report"));
}

#[test]
#[cfg(windows)]
fn crash_reports_are_chosen_in_the_settings() {
  let (stage, folder) = (Stage::drawn(), tempfile::tempdir().unwrap());
  let mut screen = starts(&stage, &folder);
  screen.desk.places.go(Place::Settings(Page::General));
  screen.settle();
  screen.click("crash-reports");
  screen.click("crash-reports-never");
  screen.settle();
  let chosen = stage.asked(|ask| match ask {
    Ask::Change(Change::CrashReports(reports)) => Some(*reports),
    _ => None,
  });
  assert_eq!(chosen, [CrashReports::Never]);
  screen.picture("crash-reports-settings");
}
