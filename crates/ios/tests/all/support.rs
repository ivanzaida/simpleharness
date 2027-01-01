use std::sync::Arc;
use std::time::Duration;

use lurq::app::window::SafeAreaInsets;
use simpleharness_ios::frame::Frame;
use simpleharness_ios::look;
use simpleharness_ios::phone::Phone;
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

fn shown(phone: Phone) -> (Screen, Phone) {
  let backstage = Arc::new(Backstage::new());
  let mut screen = Screen::new(&backstage, IPHONE_17);
  look::install(screen.app());
  i18n::install(screen.app(), &[TEXTS]);
  screen.keeps_clear(EDGES);
  screen.show::<Frame>(phone.clone());
  screen.settle();
  screen.hold_still();
  (screen, phone)
}

pub fn iphone() -> (Screen, Phone) {
  shown(Phone::new())
}

pub fn connected() -> (Screen, Phone) {
  let phone = Phone::new();
  phone.is_connected.set(true);
  shown(phone)
}

pub fn opens(id: &str) -> (Screen, Phone) {
  let (mut screen, phone) = connected();
  presses(&mut screen, &format!("chat-{id}"));
  (screen, phone)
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

pub fn keyboard_comes(screen: &mut Screen) {
  screen.keeps_clear(SafeAreaInsets {
    bottom: EDGES.bottom + KEYBOARD,
    keyboard: KEYBOARD,
    ..EDGES
  });
  screen.settle();
}
