use lurq::components::{Column, Row, Text};
use simpleharness_ui::controls::scroll;

use crate::support::Screen;

#[test]
fn screen_says_what_sticks_out_of_its_place() {
  let mut screen = Screen::of((400, 300), |_| {
    let wide = |text: &str| Row::new().width(200.0).child(Text::new(text));
    let scrolls = scroll(wide("scrolls")).width(100.0).height(50.0);
    Column::new()
      .id("all")
      .child(Row::new().width(200.0).child(wide("fits")))
      .child(Row::new().width(100.0).child(wide("sticks out")))
      .child(Row::new().width(100.0).child(scrolls))
      .into()
  });
  let out = screen.sticks_out_of("all");
  assert_eq!(out.len(), 1, "{out:#?}");
  assert!(out[0].contains("sticks out"));
}
