use std::time::Duration;

use lurq::app::events::MouseButton;
use simpleharness_handbook::start::{LEAST, SIZE};

use crate::pages::as_high_as_its_page;
use crate::support::{handbook, make_light, turn_to};

/// With the way of the cursor to where was pressed.
const RINGS_ARE_WIDE: Duration = Duration::from_millis(400);

#[test]
fn handbook_shows_the_marks_at_every_scale_while_the_agent_presses() {
  for (percent, width) in [
    (100, SIZE.0),
    (125, SIZE.0),
    (150, SIZE.0),
    (200, SIZE.0),
    (150, LEAST.0),
  ] {
    for is_light in [false, true] {
      let mut screen = handbook((width, 600));
      if is_light {
        make_light(&mut screen);
      }
      turn_to(&mut screen, "marks");
      as_high_as_its_page(&mut screen, width);
      let high = screen.bounds("page").height + 52.0;
      let factor = percent as f32 / 100.0;
      let pixels = |logical: f32| (logical * factor).round() as u32;
      screen.resize(pixels(width as f32), pixels(high));
      screen.scale(factor);
      screen.hold_still();
      for ground in ["follows-dark", "follows-light"] {
        let (x, y) = screen.bounds(ground).center();
        screen.click_at(x * factor, y * factor, MouseButton::Left, 1);
      }
      screen.after(RINGS_ARE_WIDE);
      let out = screen.sticks_out_of("page");
      assert!(out.is_empty(), "{percent} percent: {out:#?}");
      let theme = if is_light { "-light" } else { "" };
      screen.picture_of_a_moment(&format!("marks-{percent}-{width}{theme}"));
    }
  }
}
