use std::collections::BTreeSet;
use std::sync::Arc;
use std::thread;

use lurq::app::theme::IconTint;
use lurq::components::Column;
use lurq::images::{ImageSizeCap, ImageSource, decode_image};
use simpleharness_link::settings::Theme;
use simpleharness_ui::theme;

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

// Of a file that it cannot read lurq draws nothing, and says nothing.
#[test]
fn look_logos_keep_their_colours_and_the_room_that_symbols_leave_around_them() {
  const SIDE: usize = 240;
  const ROOM: usize = SIDE / 30;
  let look = theme::definition();
  for (name, colour) in [("claude", [0xD9, 0x77, 0x57]), ("deepseek", [0x4D, 0x6B, 0xFE])] {
    let logo = look.icons.svg(name).unwrap_or_else(|| panic!("{name} is no logo"));
    assert_eq!(logo.tint(), IconTint::None, "{name}");
    assert!(logo.data().is_some(), "{name} is not read as an SVG");
    let file = ImageSource::Bytes(Arc::from(logo.source().as_bytes()));
    let drawn = decode_image(&file, Some(ImageSizeCap::new(SIDE as u32, SIDE as u32))).unwrap();
    assert_eq!((drawn.width(), drawn.height()), (SIDE as u32, SIDE as u32), "{name}");
    let mut colours: BTreeSet<&[u8]> = BTreeSet::new();
    for (at, pixel) in drawn.data().chunks_exact(4).enumerate() {
      let (x, y) = (at % SIDE, at / SIDE);
      let is_inside = [x, y].iter().all(|at| (ROOM..SIDE - ROOM).contains(at));
      assert!(is_inside || pixel[3] == 0, "{name} is drawn at {x}, {y}");
      if pixel[3] == 255 {
        colours.insert(&pixel[..3]);
      }
    }
    assert_eq!(colours, BTreeSet::from([&colour[..]]), "{name}");
  }
}
