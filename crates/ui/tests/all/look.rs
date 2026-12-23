use std::thread;

use lurq::components::Column;
use simpleharness_link::settings::Theme;

use crate::support::Screen;

#[test]
fn look_is_changed_by_the_window_itself() {
  let mut screen = Screen::of((300, 200), |_| Column::new().into());
  assert!(!screen.is_light());
  let theme = screen.theme.clone();
  thread::spawn(move || theme.set(Theme::Light)).join().unwrap();
  assert!(
    !screen.is_light(),
    "nobody else changes what the window may be drawing with"
  );
  screen.turn();
  assert!(screen.is_light());
}
