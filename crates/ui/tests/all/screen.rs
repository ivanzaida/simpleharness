use std::thread;
use std::time::Duration;

use lurq::components::{Column, Row, Text};
use lurq::core::Signal;
use lurq::node::Element;
use lurq::ui::Length;
use simpleharness_ui::controls::{plain, scroll};
use simpleharness_ui::rows::row;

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

#[test]
fn screen_scrolls_to_what_is_pressed() {
  let pressed = Signal::new(0);
  let counts = pressed.clone();
  let mut screen = Screen::of((400, 300), move |_| {
    let rows = (1..=40).map(|number| {
      let pressed = counts.clone();
      let row = row(&format!("Row {number}")).id(format!("row-{number}"));
      Element::from(row.on_click(move |_| pressed.set(number)))
    });
    scroll(Column::new().with_children(rows)).height(Length::Fill).into()
  });
  for number in [40, 1, 20] {
    screen.click(&format!("row-{number}"));
    assert_eq!(pressed.get_untracked(), number);
  }
}

#[test]
fn screen_asks_whether_a_press_drags_once_all_is_quiet() {
  let news = Signal::new(0);
  let shown = news.clone();
  let mut screen = Screen::of((400, 300), move |_| plain(&format!("News {}", shown.get())).into());
  screen.backstage.runtime().spawn(async move {
    thread::sleep(Duration::from_millis(50));
    news.set(1);
  });
  assert!(!screen.click_drags((200.0, 150.0)));
  assert!(screen.shows("News 1"));
}
