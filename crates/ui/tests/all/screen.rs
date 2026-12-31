use std::thread;
use std::time::Duration;

use lurq::app::theme::MotionDuration;
use lurq::components::{Column, Row, Text};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element};
use simpleharness_link::settings::Theme;
use simpleharness_ui::controls::{icon_button, plain, scroll};
use simpleharness_ui::rows::row;
use simpleharness_ui::theme::Shade;
use tokio::task::yield_now;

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
    scroll(Column::new().with_children(rows))
      .height(Dimension::Pct(100.0))
      .into()
  });
  for number in [40, 1, 20] {
    screen.click(&format!("row-{number}"));
    assert_eq!(pressed.get_untracked(), number);
  }
}

#[test]
fn screen_loses_no_press_while_something_comes_and_goes_beside_the_button() {
  let (pressed, beside) = (Signal::new(0), Signal::new(0));
  let mut screen = Screen::of((400, 300), {
    let (pressed, beside) = (pressed.clone(), beside.clone());
    move |_| {
      let pressed = pressed.clone();
      let above = (beside.get() % 2 == 1).then(|| Row::new().width(9.0).key("above"));
      let button = plain("Press").id("press").key("press");
      Column::new()
        .with_children(above)
        .child(button.on_click(move |_| pressed.update(|pressed| *pressed += 1)))
        .into()
    }
  });
  let changes = screen.backstage.runtime().spawn(async move {
    loop {
      beside.update(|beside| *beside += 1);
      yield_now().await;
    }
  });
  for number in 1..=300 {
    screen.click("press");
    assert_eq!(pressed.get_untracked(), number);
  }
  changes.abort();
}

#[test]
fn screen_presses_what_goes_on_moving_after_the_pointer_came() {
  let (pressed, height, above) = (Signal::new(0), Signal::new(1.0), ElementRef::new());
  let grows = height.clone();
  above.observe_rect(move |above| {
    if (2.0..200.0).contains(&above.height) {
      grows.set(above.height + 40.0);
    }
  });
  let mut screen = Screen::of((400, 300), {
    let (pressed, height) = (pressed.clone(), height.clone());
    move |_| {
      let (pressed, begins) = (pressed.clone(), height.clone());
      let above = Row::new().width(9.0).height(height.get()).ref_element(above.clone());
      let button = plain("Press").id("press");
      Column::new()
        .on_mouse_enter(move || begins.set(40.0))
        .child(above)
        .child(button.on_click(move |_| pressed.update(|pressed| *pressed += 1)))
        .into()
    }
  });
  let stood = screen.bounds("press").y;
  screen.click("press");
  assert_eq!(pressed.get_untracked(), 1);
  assert_eq!(screen.bounds("press").y, stood + 199.0);
}

#[test]
fn screen_says_where_that_is_which_has_only_just_come() {
  let is_there = Signal::new(false);
  let comes = is_there.clone();
  let mut screen = Screen::of((400, 300), move |_| {
    let new = comes.get().then(|| Row::new().id("new").size(20.0, 10.0));
    Column::new().with_children(new).into()
  });
  is_there.set(true);
  assert_eq!(screen.bounds("new").height, 10.0);
}

#[test]
fn screen_says_what_can_be_pressed_and_what_the_pointer_shows_there() {
  let mut screen = Screen::of((400, 300), |_| {
    let forgets = Row::new().on_click(|_| {}).child(Text::new("Forgets its cursor"));
    let hidden = Column::new().child(Row::new().height(60.0)).child(plain("Cut off"));
    let opens = Row::new()
      .width(300.0)
      .height(40.0)
      .cursor(CursorIcon::Pointer)
      .on_click(|_| {})
      .describe("a11y_name", "Opens")
      .child(plain("In it"));
    Column::new()
      .align_items(Alignment::Start)
      .child(plain("Works"))
      .child(plain("Not now").disabled(true))
      .child(plain("Waits").loading(true))
      .child(forgets)
      .child(opens)
      .child(scroll(hidden).width(200.0).height(40.0))
      .child(Text::new("Says something"))
      .into()
  });
  let controls = screen.controls();
  let found = controls.iter().map(|control| {
    let pointed = screen.points_at(control);
    let shows: Vec<_> = pointed.iter().map(|at| (at.cursor, at.is_disabled)).collect();
    (control.name.as_str(), control.is_unavailable, shows)
  });
  let found: Vec<_> = found.collect();
  let (hand, arrow) = (CursorIcon::Pointer, CursorIcon::Default);
  assert_eq!(
    found,
    [
      ("Works", false, vec![(hand, false); 3]),
      ("Not now", false, vec![(arrow, true); 3]),
      ("Waits", true, vec![(arrow, false); 3]),
      ("Forgets its cursor", false, vec![(arrow, false); 3]),
      ("Opens", false, vec![(hand, false); 2]),
      ("In it", false, vec![(hand, false); 3]),
      ("Cut off", false, vec![]),
    ]
  );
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

#[test]
fn screen_holds_down_what_was_just_clicked_without_a_double_press() {
  let (single, double) = (Signal::new(0), Signal::new(0));
  let counts = (single.clone(), double.clone());
  let mut screen = Screen::of((400, 300), move |_| {
    let (single, double) = counts.clone();
    let name = Row::new().id("name").child(plain("Timetable"));
    name
      .on_click(move |_| single.update(|count| *count += 1))
      .on_dblclick(move |_| double.update(|count| *count += 1))
      .into()
  });
  screen.click("name");
  screen.hold_down("name");
  assert_eq!((single.get_untracked(), double.get_untracked()), (1, 0));
  screen.double_click("name");
  assert_eq!((single.get_untracked(), double.get_untracked()), (1, 1));
}

#[test]
fn screen_with_its_clock_stopped_goes_on_for_as_long_as_one_waits() {
  let mut screen = Screen::in_theme(Theme::Light, (400, 300), |ctx| {
    let button = icon_button("panel-right", "Details").id("details").mount(ctx);
    Row::new().child(button).into()
  });
  screen.hold_still();
  let (button, hovered) = (screen.bounds("details"), Shade::Raised2.value(Theme::Light));
  let is_hovered = |screen: &Screen| {
    let mut rects = screen.drawn().rects.into_iter();
    rects.any(|rect| rect.width == button.width && rect.color == hovered)
  };
  screen.hover("details");
  assert!(!is_hovered(&screen));
  let fast = screen.lasts(MotionDuration::Fast);
  screen.wait(fast);
  assert!(is_hovered(&screen));
  screen.rest();
  assert!(!screen.shows("Details"), "a tip does not come by a movement");
  screen.wait(Duration::from_secs(1));
  assert!(screen.shows("Details"));
}

#[test]
#[should_panic(expected = "a picture lets time pass")]
fn screen_with_its_clock_stopped_is_in_no_picture() {
  let mut screen = Screen::of((400, 300), |_| Row::new().into());
  screen.hold_still();
  screen.picture("never");
}
