use std::sync::{Arc, Mutex};
use std::time::Duration;

use jiff::civil::Time;
use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_ui::controls::menu_button;
use simpleharness_ui::menu::{item, menu};
use simpleharness_ui::time_list::{TimeList, Times, time_list};

use crate::parts::alone;
use crate::support::Screen;

const SIZE: (u32, u32) = (500, 500);
const HOURS: &str = "list-hours";
const MINUTES: &str = "list-minutes";
const A_WHILE: Duration = Duration::from_millis(1100);
const USUAL_SPEED: Duration = Duration::from_millis(300);

const fn time(hour: i8, minute: i8) -> Time {
  Time::constant(hour, minute, 0, 0)
}

fn any(chosen: Time) -> Times {
  Times {
    chosen,
    first_to_come: Some(time(0, 0)),
    odd_minute: None,
  }
}

const TODAY: Times = Times {
  chosen: time(14, 25),
  first_to_come: Some(time(14, 21)),
  odd_minute: None,
};

#[derive(Clone)]
struct Shown {
  times: Signal<Times>,
  heard: Arc<Mutex<Vec<Time>>>,
  top: Signal<f32>,
  in_a_menu: bool,
}

impl PartialEq for Shown {
  fn eq(&self, other: &Self) -> bool {
    self.times.id() == other.times.id()
  }
}

struct Opens {
  list: TimeList,
  around: simpleharness_ui::menu::Handle,
  on_choose: Arc<dyn Fn(Time) + Send + Sync>,
}

impl Component for Opens {
  type Props = Shown;

  fn create(ctx: &mut Ctx) -> Self {
    let Shown { times, heard, .. } = ctx.props::<Shown>().clone();
    Self {
      list: TimeList::new(ctx),
      around: simpleharness_ui::menu::Handle::new(ctx),
      on_choose: Arc::new(move |time| {
        heard.lock().unwrap().push(time);
        times.update(|times| times.chosen = time);
      }),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let shown = ctx.props::<Shown>().clone();
    let list = time_list(&self.list, "list", shown.times.get(), &self.on_choose);
    let page = Column::new().padding_top(shown.top.get()).padding_left(100.0);
    if shown.in_a_menu {
      let line = item("Time").id("opens");
      let last = item("Last").id("last").keeps_open(true).on_select(|| {});
      let around = menu(&self.around).id("around").placement(Placement::TopStart);
      let around = around.opens(line, list).item(last);
      return page
        .child(self.around.on(menu_button("Around")).id("button").mount(ctx))
        .child(around);
    }
    let button = self.list.handle().on(menu_button("Time")).id("opens");
    page.child(button.mount(ctx)).child(list)
  }
}

impl Shown {
  fn new(times: Times) -> Self {
    Self {
      times: Signal::new(times),
      heard: Arc::default(),
      top: Signal::new(20.0),
      in_a_menu: false,
    }
  }

  fn screen(&self, size: (u32, u32)) -> Screen {
    let own = self.clone();
    let mut screen = Screen::of(size, move |ctx| ctx.mount::<Opens>(own.clone()));
    screen.settle();
    screen
  }

  fn opened(&self) -> Screen {
    let mut screen = self.screen(SIZE);
    screen.click("opens");
    screen.settle();
    screen
  }

  fn heard(&self) -> Vec<Time> {
    std::mem::take(&mut self.heard.lock().unwrap())
  }
}

fn hour(number: i8) -> String {
  format!("list-hour-{number}")
}

fn minute(number: i8) -> String {
  format!("list-minute-{number}")
}

fn lit(screen: &mut Screen) -> (Option<String>, Option<String>) {
  screen.settle();
  let lane = screen.focus();
  let lit = lane
    .as_deref()
    .and_then(|lane| screen.said(lane, "a11y_activedescendant"));
  (lane, lit)
}

#[track_caller]
fn is_lit(screen: &mut Screen, lane: &str, number: &str) {
  assert_eq!(lit(screen), (Some(lane.to_owned()), Some(number.to_owned())));
}

fn types(screen: &mut Screen, digits: &str) {
  for digit in digits.chars() {
    screen.key(&digit.to_string());
  }
}

fn from_top(screen: &mut Screen, id: &str) -> f32 {
  screen.bounds(id).y - screen.bounds("list").y
}

#[test]
fn time_list_opens_with_what_is_chosen_in_sight() {
  for (chosen, hour_at, minute_at) in [
    (time(9, 0), 76.0, 4.0),
    (time(14, 25), 76.0, 76.0),
    (time(0, 10), 4.0, 64.0),
    (time(23, 55), 210.0 - 4.0 - 28.0, 210.0 - 4.0 - 28.0),
  ] {
    let mut screen = Shown::new(any(chosen)).opened();
    let list = screen.bounds("list");
    assert_eq!((list.width, list.height), (160.0, 210.0));
    let ids = [hour(chosen.hour()), minute(chosen.minute())];
    let at = ids.each_ref().map(|id| from_top(&mut screen, id));
    assert_eq!(at, [hour_at, minute_at], "{chosen}");
    let [one, other] = ids.each_ref().map(|id| screen.bounds(id));
    assert_eq!((one.x, one.width, one.height), (list.x + 4.0, 71.5, 28.0));
    assert_eq!((other.x, other.width), (list.x + 84.5, 71.5));
    assert_eq!(screen.sticks_out_of("list-hour-9"), [""; 0]);
  }
}

#[test]
fn time_list_looks_as_it_is_drawn() {
  let odd = Times {
    odd_minute: Some(7),
    ..any(time(9, 7))
  };
  for (name, times) in [
    ("time-list", any(time(9, 0))),
    ("time-list-today", TODAY),
    ("time-list-odd", odd),
  ] {
    let mut screen = Shown::new(times).opened();
    if name == "time-list" {
      screen.hover("list-minute-15");
      screen.settle();
    }
    screen.picture(name);
  }
}

#[test]
fn time_list_goes_on_from_the_hour_to_the_minutes_and_closes_with_one() {
  for by_key in [false, true] {
    let shown = Shown::new(any(time(9, 0)));
    let mut screen = shown.opened();
    is_lit(&mut screen, HOURS, "9");
    match by_key {
      false => screen.click(&hour(18)),
      true => {
        types(&mut screen, "18");
        screen.key("Enter");
      }
    }
    is_lit(&mut screen, MINUTES, "00");
    assert_eq!(shown.heard(), [time(18, 0)]);
    match by_key {
      false => screen.click(&minute(30)),
      true => {
        types(&mut screen, "30");
        screen.key("Space");
      }
    }
    screen.settle();
    assert_eq!(shown.heard(), [time(18, 30)]);
    assert!(!screen.is_there("list"));
    assert_eq!(screen.focus().as_deref(), Some("opens"));
  }
}

#[test]
fn time_list_is_moved_through_with_the_arrow_keys() {
  let shown = Shown::new(any(time(22, 0)));
  let mut screen = shown.opened();
  for (key, lane, number) in [
    ("Down", HOURS, "23"),
    ("Down", HOURS, "0"),
    ("Up", HOURS, "23"),
    ("Left", HOURS, "23"),
    ("Right", MINUTES, "00"),
    ("Right", MINUTES, "00"),
    ("Up", MINUTES, "55"),
    ("Down", MINUTES, "00"),
    ("End", MINUTES, "55"),
    ("Left", HOURS, "23"),
    ("Home", HOURS, "0"),
  ] {
    screen.key(key);
    is_lit(&mut screen, lane, number);
    let id = if lane == HOURS { "hour" } else { "minute" };
    let number: i8 = number.parse().unwrap();
    assert!(screen.in_view(&format!("list-{id}-{number}")), "{key}");
  }
  assert_eq!(shown.heard(), [], "nothing is taken by that");
  screen.hold("Down", 7);
  is_lit(&mut screen, HOURS, "7");
  screen.key("Esc");
  screen.settle();
  assert!(!screen.is_there("list"));
  assert_eq!(shown.heard(), []);
}

#[test]
fn time_list_goes_to_the_number_that_is_typed() {
  let shown = Shown::new(any(time(9, 0)));
  let mut screen = shown.opened();
  let mut goes = |keys: &str, lane: &str, number: &str| {
    for key in keys.split(' ') {
      if key == "..." {
        screen.wait(A_WHILE);
        continue;
      }
      screen.key(key);
      screen.wait(USUAL_SPEED);
    }
    is_lit(&mut screen, lane, number);
    screen.wait(A_WHILE);
  };
  for (keys, number) in [
    ("1", "1"),
    ("1 8", "18"),
    ("1 ... 8", "8"),
    ("0 9", "9"),
    ("2 3", "23"),
    ("2 7", "7"),
    ("0", "0"),
    ("A", "0"),
    ("Shift+1 Shift+8", "18"),
    ("Ctrl+2", "18"),
  ] {
    goes(keys, HOURS, number);
  }
  goes("Right 3", MINUTES, "30");
  goes("3 5", MINUTES, "35");
  goes("5", MINUTES, "05");
  goes("5 5", MINUTES, "55");
  goes("0 5", MINUTES, "05");
  goes("4 1", MINUTES, "10");
  goes("7", MINUTES, "10");
}

#[test]
fn time_list_takes_what_is_typed_when_one_goes_on_without_enter() {
  for (keys, heard, is_open) in [
    ("1 8 Tab", vec![time(18, 0)], false),
    ("1 8 Shift+Tab", vec![time(18, 0)], false),
    ("1 8 Down Tab", vec![time(19, 0)], false),
    ("1 8 Right 3 0 Enter", vec![time(18, 0), time(18, 30)], false),
    ("1 8 Right 3 0 Tab", vec![time(18, 0), time(18, 30)], false),
    ("Right 3 0 Left", vec![time(9, 30)], true),
    ("Right 3 0 Left 1 8 Tab", vec![time(9, 30), time(18, 30)], false),
    ("1 8 Enter Tab", vec![time(18, 0)], false),
    ("1 8 Esc", vec![], false),
    ("Down Down Tab", vec![time(11, 0)], false),
    ("Down Shift+Tab", vec![time(10, 0)], false),
    ("End Tab", vec![time(23, 0)], false),
    ("Right Down Tab", vec![time(9, 5)], false),
    ("Down Right Tab", vec![], false),
    ("Down Esc", vec![], false),
    ("Tab", vec![], false),
  ] {
    let shown = Shown::new(any(time(9, 0)));
    let mut screen = shown.opened();
    for key in keys.split(' ') {
      screen.key(key);
    }
    screen.settle();
    assert_eq!(shown.heard(), heard, "{keys}");
    assert_eq!(screen.is_there("list"), is_open, "{keys}");
  }
}

#[test]
fn time_list_takes_what_is_typed_when_the_pointer_goes_on() {
  let typed = |shown: &Shown| {
    let mut screen = shown.opened();
    types(&mut screen, "18");
    screen
  };
  let shown = Shown::new(any(time(9, 0)));
  let mut screen = typed(&shown);
  screen.hover(&hour(12));
  is_lit(&mut screen, HOURS, "12");
  assert_eq!(shown.heard(), []);
  screen.click(&minute(30));
  assert_eq!(shown.heard(), [time(18, 0), time(18, 30)]);

  for (goes_on, expected) in [
    ("beside", vec![time(18, 30)]),
    ("another hour", vec![time(12, 30)]),
    ("Tab", vec![time(18, 30)]),
  ] {
    shown.times.set(any(time(9, 30)));
    let mut screen = typed(&shown);
    screen.hover(&hour(12));
    screen.settle();
    match goes_on {
      "beside" => screen.click_at(450.0, 450.0, lurq::app::events::MouseButton::Left, 1),
      "another hour" => screen.click(&hour(12)),
      key => screen.key(key),
    }
    screen.settle();
    assert_eq!(shown.heard(), expected, "{goes_on}");
  }

  shown.times.set(TODAY);
  let mut screen = typed(&shown);
  screen.click(&minute(5));
  assert_eq!(screen.focus().as_deref(), Some(MINUTES), "it is over, but is pressed");
  types(&mut screen, "30");
  screen.key("Enter");
  assert_eq!(shown.heard(), [time(18, 25), time(18, 30)]);

  shown.times.set(any(time(9, 30)));
  let mut screen = shown.opened();
  screen.hover(&hour(12));
  screen.settle();
  screen.key("Tab");
  assert_eq!(shown.heard(), [], "nobody has meant that one");

  for (keys, goes_on, expected) in [
    ("Down", "beside", vec![]),
    ("Down", "over another", vec![]),
    ("over another", "Down", vec![time(13, 30)]),
  ] {
    let mut screen = shown.opened();
    for step in [keys, goes_on] {
      match step {
        "beside" => screen.click_at(450.0, 450.0, lurq::app::events::MouseButton::Left, 1),
        "over another" => screen.hover(&hour(12)),
        key => screen.key(key),
      }
      screen.settle();
    }
    screen.key("Tab");
    assert_eq!(shown.heard(), expected, "{keys}, then {goes_on}");
  }
}

#[test]
fn time_list_shows_the_minute_that_an_hour_moves_to() {
  let shown = Shown::new(Times {
    first_to_come: Some(time(14, 51)),
    ..any(time(18, 0))
  });
  let mut screen = shown.opened();
  assert!(!screen.in_view(&minute(55)));
  for key in ["1", "4", "Right"] {
    screen.key(key);
  }
  is_lit(&mut screen, MINUTES, "55");
  assert_eq!(shown.heard(), [time(14, 55)]);
  assert!(screen.in_view(&minute(55)));
}

#[test]
fn time_list_takes_a_key_that_is_held_only_once() {
  for key in ["Enter", "Space"] {
    let shown = Shown::new(any(time(9, 0)));
    let mut screen = shown.opened();
    screen.hold("1", 3);
    is_lit(&mut screen, HOURS, "1");
    screen.hold(key, 5);
    is_lit(&mut screen, MINUTES, "00");
    assert_eq!(shown.heard(), [time(1, 0)], "{key}");
  }
}

#[test]
fn time_list_lets_nobody_choose_what_is_over() {
  let shown = Shown::new(TODAY);
  let mut screen = shown.opened();
  for (id, can_be) in [
    (hour(13), false),
    (hour(14), true),
    (hour(15), true),
    (minute(20), false),
    (minute(25), true),
  ] {
    let is_off = screen.said(&id, "a11y_disabled");
    assert_eq!(is_off.as_deref(), Some(if can_be { "false" } else { "true" }), "{id}");
  }
  screen.click(&hour(13));
  screen.click(&minute(20));
  screen.settle();
  assert_eq!(shown.heard(), []);
  assert!(screen.is_there("list"));
  screen.click(&hour(15));
  is_lit(&mut screen, MINUTES, "25");
  assert_eq!(screen.said(&minute(0), "a11y_disabled").as_deref(), Some("false"));
  screen.click(&minute(0));
  assert_eq!(shown.heard(), [time(15, 25), time(15, 0)]);

  screen.settle();
  screen.click("opens");
  is_lit(&mut screen, HOURS, "15");
  screen.key("Up");
  screen.key("Enter");
  is_lit(&mut screen, MINUTES, "25");
  assert_eq!(shown.heard(), [time(14, 25)], "14:00 is over");
  screen.key("Left");
  screen.key("Up");
  is_lit(&mut screen, HOURS, "23");
  screen.key("Down");
  is_lit(&mut screen, HOURS, "14");
  screen.key("1");
  is_lit(&mut screen, HOURS, "14");
}

#[test]
fn time_list_has_a_row_for_another_minute() {
  let shown = Shown::new(Times {
    odd_minute: Some(7),
    ..any(time(9, 7))
  });
  let mut screen = shown.opened();
  assert_eq!(from_top(&mut screen, "list-minute-7"), 64.0);
  assert_eq!(from_top(&mut screen, "list-minute-10"), 94.0);
  screen.click(&hour(10));
  is_lit(&mut screen, MINUTES, "07");
  screen.key("Down");
  screen.key("Enter");
  assert_eq!(shown.heard(), [time(10, 7), time(10, 10)]);
  screen.settle();
  screen.click("opens");
  screen.settle();
  assert!(screen.is_there("list-minute-7"));

  let now = Times {
    chosen: time(14, 0),
    first_to_come: Some(time(14, 56)),
    odd_minute: Some(57),
  };
  let shown = Shown::new(now);
  let mut screen = shown.opened();
  screen.click(&hour(14));
  assert_eq!(shown.heard(), [time(14, 57)], "nothing else of this hour is to come");
}

#[test]
fn time_list_goes_on_while_it_is_open() {
  let shown = Shown::new(TODAY);
  let mut screen = shown.opened();
  screen.key("Right");
  is_lit(&mut screen, MINUTES, "25");
  let later = |first_to_come| Times { first_to_come, ..TODAY };
  shown.times.set(later(Some(time(14, 26))));
  is_lit(&mut screen, MINUTES, "30");
  assert_eq!(screen.said(&minute(25), "a11y_selected").as_deref(), Some("true"));
  assert_eq!(screen.said(&minute(25), "a11y_disabled").as_deref(), Some("true"));

  shown.times.set(later(Some(time(14, 56))));
  assert_eq!(lit(&mut screen), (Some(MINUTES.to_owned()), None));
  assert_eq!(screen.said(&hour(14), "a11y_disabled").as_deref(), Some("true"));
  screen.key("Down");
  screen.key("Enter");
  assert_eq!(shown.heard(), []);
  screen.key("Left");
  is_lit(&mut screen, HOURS, "15");

  shown.times.set(later(None));
  assert_eq!(lit(&mut screen), (Some(HOURS.to_owned()), None));
  for key in ["Down", "Up", "Home", "End", "1", "Enter", "Right", "Left"] {
    screen.key(key);
  }
  assert_eq!(shown.heard(), []);
  assert!(screen.is_there("list"));
}

#[test]
fn time_list_scrolls_the_side_that_the_wheel_is_turned_over() {
  let mut screen = Shown::new(any(time(9, 0))).opened();
  let at = |screen: &mut Screen| [hour(9), minute(0)].map(|id| from_top(screen, &id));
  let before = at(&mut screen);
  screen.scroll(MINUTES, 60.0);
  screen.settle();
  assert_eq!(at(&mut screen), [before[0], before[1] - 60.0]);
  screen.scroll(HOURS, 30.0);
  screen.settle();
  assert_eq!(at(&mut screen), [before[0] - 30.0, before[1] - 60.0]);
  let (lane, number) = lit(&mut screen);
  assert_eq!(lane.as_deref(), Some(HOURS), "it is under the pointer");
  assert!(screen.in_view(&format!("list-hour-{}", number.unwrap())));
}

#[test]
fn time_list_follows_the_pointer_only_where_that_is_moved() {
  let mut screen = Shown::new(any(time(9, 0))).opened();
  let points = |screen: &mut Screen, id: &str, right: f32| {
    let (x, y) = screen.bounds(id).center();
    screen.hover_at(x + right, y);
  };
  points(&mut screen, "list-hour-11", 0.0);
  is_lit(&mut screen, HOURS, "11");
  points(&mut screen, "list-minute-20", 0.0);
  is_lit(&mut screen, MINUTES, "20");

  screen.click("list-hour-10");
  is_lit(&mut screen, MINUTES, "00");
  screen.key("3");
  points(&mut screen, "list-hour-10", 1.0);
  is_lit(&mut screen, MINUTES, "30");

  points(&mut screen, "list-hour-11", 0.0);
  is_lit(&mut screen, HOURS, "11");
  screen.key("End");
  is_lit(&mut screen, HOURS, "23");
  screen.wait(A_WHILE);
  is_lit(&mut screen, HOURS, "23");
}

#[test]
fn time_list_is_read_as_two_lists() {
  let mut screen = Shown::new(TODAY).opened();
  for (id, name, count, chosen) in [(HOURS, "Hours", 24, hour(14)), (MINUTES, "Minutes", 12, minute(25))] {
    assert_eq!(screen.said(id, "a11y_role").as_deref(), Some("listbox"));
    assert_eq!(screen.said(id, "a11y_name").as_deref(), Some(name));
    let options = screen.ids(&chosen[..chosen.rfind('-').unwrap() + 1]);
    assert_eq!(options.len(), count);
    for option in options {
      assert_eq!(screen.said(&option, "a11y_role").as_deref(), Some("option"));
      let is_chosen = screen.said(&option, "a11y_selected").as_deref() == Some("true");
      assert_eq!(is_chosen, option == chosen, "{option}");
    }
  }
  assert_eq!(screen.said("list-minute-5", "a11y_name").as_deref(), Some("05"));
}

#[test]
fn time_list_is_as_high_as_there_is_room() {
  let shown = Shown::new(any(time(18, 45)));
  let mut screen = shown.screen((400, 300));
  for (top, is_below) in [(20.0, true), (130.0, true), (200.0, false)] {
    shown.top.set(top);
    screen.settle();
    screen.click("opens");
    screen.settle();
    let (list, button) = (screen.bounds("list"), screen.bounds("opens"));
    let height = match is_below {
      true => 300.0 - 8.0 - button.y - button.height - 4.0,
      false => button.y - 4.0 - 8.0,
    };
    assert!(list.y >= 8.0 && list.y + list.height <= 292.0, "{list:?}");
    assert_eq!(list.y >= button.y + button.height, is_below, "{list:?} at {top}");
    assert!(is_below || list.y + list.height <= button.y, "{list:?} at {top}");
    assert_eq!(list.height, height.min(210.0), "at {top}");
    for id in [hour(18), minute(45)] {
      assert!(screen.in_view(&id), "{id} at {top}");
    }
    screen.key("Esc");
    screen.settle();
  }

  shown.top.set(20.0);
  screen.settle();
  screen.click("opens");
  screen.settle();
  screen.key("End");
  screen.resize(400, 200);
  screen.settle();
  assert!(screen.bounds("list").height < 160.0);
  is_lit(&mut screen, HOURS, "23");
  assert!(screen.in_view(&hour(23)), "it stays in sight");
}

#[test]
fn time_list_in_a_menu_keeps_the_left_arrow_for_itself() {
  let shown = Shown {
    in_a_menu: true,
    top: Signal::new(400.0),
    ..Shown::new(any(time(9, 0)))
  };
  let mut screen = shown.screen(SIZE);
  screen.click("button");
  screen.settle();
  screen.key("Enter");
  is_lit(&mut screen, HOURS, "9");
  let (list, around, line) = (screen.bounds("list"), screen.bounds("around"), screen.bounds("opens"));
  assert_eq!(list.x + list.width, around.x + around.width);
  assert_eq!(list.y + list.height, line.y - 4.0);
  screen.key("Right");
  is_lit(&mut screen, MINUTES, "00");
  for _ in 0..2 {
    screen.key("Left");
    is_lit(&mut screen, HOURS, "9");
  }
  screen.key("Esc");
  screen.settle();
  assert!(!screen.is_there("list") && screen.is_there("around"));
  assert_eq!(screen.focus().as_deref(), Some("opens"));
  screen.key("Down");
  assert_eq!(screen.focus().as_deref(), Some("last"));

  screen.click("opens");
  is_lit(&mut screen, HOURS, "9");
  let list = screen.bounds("list");
  screen.click_at(list.x + 80.0, list.y + 100.0, lurq::app::events::MouseButton::Left, 1);
  screen.key("Down");
  is_lit(&mut screen, HOURS, "10");
}

#[test]
fn time_list_is_there_and_gone_at_once_without_animations() {
  let shown = Shown::new(any(time(9, 0)));
  let mut screen = shown.screen(SIZE);
  screen.hold_still();
  screen.reduce_motion();
  screen.click("opens");
  assert_eq!(screen.seen("list-hour-9"), 1.0);
  screen.key("Right");
  screen.key("Down");
  screen.key("Enter");
  assert_eq!(shown.heard(), [time(9, 5)]);
  assert!(!screen.is_there("list"));
}

#[test]
fn time_list_draws_only_what_changes() {
  let _alone = alone();
  let shown = Shown::new(any(time(9, 0)));
  let mut screen = shown.opened();
  let moved = screen.renders(|screen| screen.key("Down"));
  assert_eq!(moved.into_iter().collect::<Vec<_>>(), [("Number", 1), ("OneSide", 1)]);
  let chosen = screen.renders(|_| shown.times.set(any(time(9, 20))));
  assert_eq!(chosen["Number"], 2, "the check goes from one to the other: {chosen:?}");
}
