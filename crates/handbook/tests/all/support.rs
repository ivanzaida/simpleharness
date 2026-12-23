use std::sync::Arc;

use lurq::app::events::MouseButton;
use simpleharness_handbook::frame::{Book, Frame};
use simpleharness_handbook::pages::{self, Page};
use simpleharness_ui::screen::{Backstage, Screen};

pub fn handbook(size: (u32, u32)) -> Screen {
  let backstage = Arc::new(Backstage::new());
  let mut screen = Screen::new(&backstage, size);
  screen.show::<Frame>(Book::new(backstage.clock.clone()));
  screen
}

pub fn listed() -> impl Iterator<Item = &'static Page> {
  pages::filled().flat_map(|(_, pages)| pages)
}

pub fn turn_to(screen: &mut Screen, page: &str) {
  screen.click(&format!("page-{page}"));
  screen.settle();
}

pub fn light(screen: &mut Screen) -> (f32, f32) {
  let look = screen.bounds("look");
  (look.x + look.width * 0.75, look.y + look.height / 2.0)
}

pub fn press_light(screen: &mut Screen) {
  let (x, y) = light(screen);
  screen.click_at(x, y, MouseButton::Left, 1);
}

pub fn make_light(screen: &mut Screen) {
  press_light(screen);
  assert!(screen.is_light());
}
