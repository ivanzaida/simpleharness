use std::path::Path;

use simpleharness::place::{Page, Place};
use simpleharness_link::fault::{Program, report};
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
