use std::ffi::OsString;
use std::path::Path;

use simpleharness::address::{Started, comes_with, listens, started};
use simpleharness::computers::Computers;
use simpleharness::known::Connection;
use simpleharness::place::{Page, Place};
use simpleharness_link::address::of_chat;
use simpleharness_link::chat::ChatId;
use simpleharness_link::local::door::Door;
use tokio_util::task::AbortOnDropHandle;

use crate::support::scene::{CSV, FERRY_TIMES, HEIC, LINKS};
use crate::support::screen::Screen;
use crate::support::stage::{Reach, Stage};

fn now(screen: &Screen) -> Place {
  screen.desk.places.now().get_untracked()
}

fn starts(stage: &Stage, data: &Path, argument: Option<&str>) -> Option<(Door, Option<ChatId>)> {
  match stage.block_on(started(data, argument.map(OsString::from))) {
    Started::HandedOver => None,
    Started::AsWindow { door, chat } => Some((door.expect("it has a door"), chat.map(|chat| chat.chat()))),
  }
}

#[test]
fn address_opens_its_chat_in_the_window_that_is_there() {
  let folder = tempfile::tempdir().unwrap();
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.desk.places.go(Place::Settings(Page::General));
  let (door, chat) = starts(&stage, folder.path(), None).expect("nobody else is there");
  assert_eq!(chat, None);
  let listening = stage.runtime().spawn(listens(door, screen.desk.clone().into()));
  let _listening = AbortOnDropHandle::new(listening);

  assert!(starts(&stage, folder.path(), Some(&of_chat(HEIC))).is_none());
  screen.until("it is in front with the chat", |screen| {
    now(screen) == Place::Chat(HEIC) && stage.came_to_front() == 1
  });
  let long = of_chat(CSV) + &"0".repeat(1000);
  for (times, other) in [
    "simpleharness://chat/999",
    "simpleharness://chat/7/../../settings",
    "simpleharness:settings",
    r"C:\Windows\System32\cmd.exe",
    "",
    &long,
  ]
  .into_iter()
  .enumerate()
  {
    assert!(starts(&stage, folder.path(), Some(other)).is_none());
    screen.until("it comes to the front", |_| stage.came_to_front() == times + 2);
    screen.settle();
    assert_eq!(now(&screen), Place::Chat(HEIC), "{other}");
  }
}

#[test]
fn address_that_the_system_tells_the_window_opens_its_chat() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  let computers = Computers::from(screen.desk.clone());
  comes_with(&computers, &of_chat(HEIC));
  screen.settle();
  assert_eq!((now(&screen), stage.came_to_front()), (Place::Chat(HEIC), 1));
  for other in ["simpleharness://chat/7/../../settings", "simpleharness:settings", ""] {
    comes_with(&computers, other);
    screen.settle();
    assert_eq!(now(&screen), Place::Chat(HEIC), "{other}");
  }
}

#[test]
fn address_makes_a_window_if_none_is_open() {
  let folder = tempfile::tempdir().unwrap();
  let stage = Stage::drawn();
  let address = of_chat(HEIC);
  let (door, chat) = starts(&stage, folder.path(), Some(&address)).expect("nobody else is there");
  assert_eq!(chat, Some(HEIC));
  drop(door);
  let (_door, chat) = starts(&stage, folder.path(), Some("simpleharness://chat/x")).expect("it is gone");
  assert_eq!(chat, None);
}

#[test]
fn address_waits_until_the_runner_has_told_its_chats_and_the_last_one_counts() {
  let stage = Stage::drawn();
  stage.reach(Reach::Fails("The file is missing.".to_owned()));
  let mut screen = Screen::on(&stage);
  screen.until("there is no runner", |screen| {
    let connection = screen.desk.known.connection().get_untracked();
    matches!(connection, Connection::Gone { .. })
  });
  screen.desk.opens(CSV);
  screen.desk.opens(HEIC);
  stage.reach(Reach::Works);
  screen.desk.known.try_again();
  screen.until("its chat is there", |screen| now(screen) == Place::Chat(HEIC));
  screen.settle();
  assert_eq!(now(&screen), Place::Chat(HEIC));
}

#[test]
fn address_of_a_chat_that_is_not_there_leaves_the_window_as_it_was() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(LINKS);
  stage.change(|world| {
    world.chats.retain(|chat| chat.listed.id != HEIC);
    world.settings.projects.retain(|project| project.folder != FERRY_TIMES);
  });
  screen.settle();
  for gone in [HEIC, CSV, ChatId::MAX] {
    screen.desk.opens(gone);
    screen.settle();
    assert_eq!(now(&screen), Place::Chat(LINKS), "{gone}");
  }
}
