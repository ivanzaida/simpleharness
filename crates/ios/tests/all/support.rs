use std::sync::Arc;
use std::time::Duration;

use lurq::app::window::SafeAreaInsets;
use simpleharness_ios::frame::Frame;
use simpleharness_ios::look;
use simpleharness_ios::made_up::{Entry, USUAL, World};
use simpleharness_ios::phone::{Connection, Phone};
use simpleharness_ios::start::TEXTS;
use simpleharness_ui::i18n;
use simpleharness_ui::screen::{Backstage, Screen};

const IPHONE_17: (u32, u32) = (402, 874);
const EDGES: SafeAreaInsets = SafeAreaInsets {
  top: 62.0,
  right: 0.0,
  bottom: 34.0,
  left: 0.0,
  keyboard: 0.0,
};
const KEYBOARD: f32 = 302.0;

pub fn iphone() -> (Screen, Connection) {
  let connection = Connection::new();
  (shown(&connection), connection)
}

fn shown(connection: &Connection) -> Screen {
  let backstage = Arc::new(Backstage::new());
  let mut screen = Screen::new(&backstage, IPHONE_17);
  look::install(screen.app());
  i18n::install(screen.app(), &[TEXTS]);
  screen.keeps_clear(EDGES);
  screen.show::<Frame>(connection.clone());
  screen.settle();
  screen.hold_still();
  screen
}

pub fn connected() -> (Screen, Phone) {
  connected_with(USUAL)
}

pub fn connected_with(code: &str) -> (Screen, Phone) {
  let connection = Connection::new();
  let phone = connection.connects(World::of(code).unwrap());
  (shown(&connection), phone)
}

pub fn opens(id: &str) -> (Screen, Phone) {
  opens_with(USUAL, id)
}

pub fn opens_with(code: &str, id: &str) -> (Screen, Phone) {
  let (mut screen, phone) = connected_with(code);
  presses(&mut screen, &format!("chat-{id}"));
  (screen, phone)
}

#[track_caller]
pub fn searches(screen: &mut Screen, words: &str) {
  presses(screen, "search");
  assert_eq!(screen.focus().as_deref(), Some("query"));
  screen.write(words);
  screen.settle();
}

/// Without a pointer: where a sheet stands on the screen is not in the bounds of what is in it.
#[track_caller]
pub fn presses(screen: &mut Screen, id: &str) {
  screen.press_without_a_pointer(id);
  rests(screen);
}

/// A sheet comes and goes by a timer besides its motion.
pub fn rests(screen: &mut Screen) {
  screen.draws_in(Duration::from_millis(1600));
  screen.settle();
}

#[track_caller]
pub fn holds(screen: &mut Screen, id: &str) {
  screen.hold_with_finger(id);
  rests(screen);
}

pub fn keyboard_goes(screen: &mut Screen) {
  screen.keeps_clear(EDGES);
  screen.settle();
}

pub fn keyboard_comes(screen: &mut Screen) {
  screen.keeps_clear(SafeAreaInsets {
    bottom: EDGES.bottom + KEYBOARD,
    keyboard: KEYBOARD,
    ..EDGES
  });
  screen.settle();
}

#[track_caller]
pub fn last_sent(phone: &Phone, chat: &str) -> String {
  let talk = phone.live(chat).talk.get_untracked();
  let sent = talk.into_iter().rev().find_map(|entry| match entry {
    Entry::Yours { yours, .. } => Some(yours),
    _ => None,
  });
  sent.expect("each chat begins with one")
}
