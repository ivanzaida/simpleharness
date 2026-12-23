use lurq::components::{Column, Row};
use simpleharness_ui::page::setting;

use crate::support::Screen;

#[test]
fn page_leaves_no_room_for_a_note_that_is_not_there() {
  let mut screen = Screen::of((600, 300), |_| {
    Column::new()
      .child(setting("Start with", "", Row::new()).id("bare"))
      .child(setting("Start with", "Now Claude Code, Work", Row::new()).id("noted"))
      .into()
  });
  assert!(screen.bounds("bare").height < screen.bounds("noted").height);
}
