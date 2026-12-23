//! Dark and light.

use simpleharness_link::settings::Theme;

use crate::support::screen::Screen;
use crate::support::stage::Stage;

/// If the thread that hears the runner's news did it, the window could stand still over that: `frame.rs` says why.
#[test]
fn look_is_changed_by_the_window_itself() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  assert!(!screen.is_light());
  stage.change(|world| world.settings.general.theme = Theme::Light);
  let settings = screen.desk.known.settings().clone();
  stage.until("the window knows of it", || {
    settings.get_untracked().general.theme == Theme::Light
  });
  stage.settle();
  assert!(
    !screen.is_light(),
    "nobody else changes what the window may be drawing with"
  );
  screen.turn();
  assert!(screen.is_light());
}
