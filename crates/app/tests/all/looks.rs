use std::time::Duration;

use simpleharness::place::{Page, Place};
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::Ask;

use crate::support::scene::{CSV, HEIC, PHOTO_SORTER};
use crate::support::screen::Screen;
use crate::support::stage::Stage;

const A_MOMENT: Duration = Duration::from_secs(1);

fn told(stage: &Stage) -> Vec<Option<ChatId>> {
  stage.asked(|ask| match ask {
    Ask::LooksAt(chat) => Some(*chat),
    _ => None,
  })
}

#[test]
fn looks_are_told_to_the_runner_once_for_every_chat_that_somebody_has_before_them() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.desk.places.go(Place::Settings(Page::General));
  screen.settle();
  stage.forget_asked();
  let goes = |screen: &mut Screen, place: Place| {
    screen.desk.places.go(place);
    screen.settle();
  };
  goes(&mut screen, Place::Chat(CSV));
  goes(&mut screen, Place::Chat(CSV));
  goes(&mut screen, Place::Chat(HEIC));
  assert_eq!(told(&stage), [Some(CSV), Some(HEIC)]);
  let new = Place::NewChat {
    project: Some(PHOTO_SORTER.to_owned()),
  };
  goes(&mut screen, new);
  goes(&mut screen, Place::Settings(Page::General));
  screen.desk.places.back();
  screen.desk.places.back();
  screen.settle();
  assert_eq!(told(&stage), [Some(CSV), Some(HEIC), None, Some(HEIC)]);
}

#[test]
fn looks_end_when_another_program_is_in_front_and_when_the_window_is_minimized() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.settle();
  stage.forget_asked();
  let in_front = screen.desk.places.in_front().clone();
  in_front.set(false);
  screen.settle();
  assert_eq!(told(&stage), [None]);
  in_front.set(true);
  screen.settle();
  assert_eq!(told(&stage), [None, Some(CSV)]);

  stage.is_in_front(false);
  stage.wait(A_MOMENT);
  screen.settle();
  assert_eq!(told(&stage), [None, Some(CSV), None]);
  stage.is_in_front(true);
  stage.wait(A_MOMENT);
  stage.wait(A_MOMENT);
  screen.settle();
  assert_eq!(told(&stage), [None, Some(CSV), None, Some(CSV)]);
}

#[test]
fn looks_are_told_to_the_next_runner_as_well() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.settle();
  stage.forget_asked();
  stage.crash();
  screen.until("the next runner knows it", |_| told(&stage) == [Some(CSV)]);
  stage.chat(CSV, |chat| chat.listed.title = "Another name".to_owned());
  screen.settle();
  assert_eq!(told(&stage), [Some(CSV)]);
}
