use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use lurq::components::{Column, Row, TextInput};
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use simpleharness_link::later::{Every, First, Times, When};
use simpleharness_ui::menu::Handle;
use simpleharness_ui::screen::{time, zone};
use simpleharness_ui::send_later::SendLater;

use crate::support::Screen;

const LATER: &str = "message-later";
const MENU: &str = "message-later-menu";
const DAY: &str = "message-later-day";
const TIME: &str = "message-later-time";
const REPEAT: &str = "message-later-repeat";
const TIMES: &str = "message-later-times";
const SEND: &str = "message-later-send";
const SAYS: &str = "message-later-says";
const ONLY_IF_ON: &str = "Sent only if this computer is on.";
const BOX_TOP: f32 = 500.0;

#[derive(Clone)]
struct Shown {
  times: Option<Times>,
  is_there: Signal<bool>,
  sent: Arc<Mutex<Vec<When>>>,
}

impl Shown {
  fn new(times: Option<Times>) -> Self {
    Self {
      times,
      is_there: Signal::new(true),
      sent: Arc::default(),
    }
  }

  fn screen(&self, size: (u32, u32), top: f32) -> Screen {
    let (own, above, sent) = (self.clone(), ElementRef::new(), self.sent.clone());
    let on_send: Arc<dyn Fn(When) + Send + Sync> = Arc::new(move |when| sent.lock().unwrap().push(when));
    let (words, handle) = (Signal::new("Look at the log.".to_owned()), OnceLock::new());
    let mut screen = Screen::of(size, move |ctx| {
      let later = SendLater {
        id: LATER.into(),
        above: above.clone(),
        handle: handle.get_or_init(|| Handle::new(ctx)).clone(),
        times: own.times.clone(),
        is_disabled: false,
        on_send: on_send.clone(),
      };
      let later = own.is_there.get().then(|| Element::from(later));
      Column::new()
        .padding_top(top)
        .child(
          Column::new()
            .id("box")
            .width(600.0)
            .height(76.0)
            .ref_element(above.clone())
            .child(TextInput::new(words.clone()).tab_index(0).id("words"))
            .child(Row::new().padding_left(36.0).with_children(later)),
        )
        .into()
    });
    screen.settle();
    screen
  }

  fn opened(&self) -> Screen {
    let mut screen = self.screen((700, 600), BOX_TOP);
    screen.click("words");
    screen.click(LATER);
    screen.awaits_id(MENU);
    screen
  }

  fn at_another(&self) -> Screen {
    let mut screen = self.opened();
    screen.click("message-later-another");
    screen.awaits_id(TIME);
    screen.settle();
    screen
  }

  fn taken(&self) -> Vec<When> {
    std::mem::take(&mut self.sent.lock().unwrap())
  }
}

fn at(first: &str, every: Option<Every>) -> When {
  When {
    first: First::At(first.to_owned()),
    every,
  }
}

fn hour(hour: i8) -> String {
  format!("{TIMES}-hour-{hour}")
}

fn minute(minute: i8) -> String {
  format!("{TIMES}-minute-{minute}")
}

fn picks_a_time(screen: &mut Screen, at: (i8, i8)) {
  screen.click(TIME);
  screen.awaits_id(TIMES);
  screen.settle();
  screen.click(&hour(at.0));
  screen.settle();
  screen.click(&minute(at.1));
  screen.settle();
  assert!(!screen.is_there(TIMES) && screen.is_there(MENU));
}

fn says(screen: &Screen, line: &str) -> String {
  screen.text(&format!("{line}-detail"))
}

fn takes_no_press(screen: &mut Screen, id: &str) -> bool {
  let before = says_all(screen);
  screen.click(id);
  screen.settle();
  screen.is_there(id) && says_all(screen) == before
}

fn says_all(screen: &Screen) -> [String; 3] {
  [DAY, TIME, REPEAT].map(|line| says(screen, line))
}

fn picks(screen: &mut Screen, line: &str, choice: &str) {
  screen.click(&format!("message-later-{line}"));
  screen.awaits_id(&format!("message-later-{choice}"));
  screen.settle();
  screen.click(&format!("message-later-{choice}"));
  screen.settle();
}

#[test]
fn send_later_offers_an_hour_and_tomorrow_above_the_box() {
  let shown = Shown::new(None);
  let mut screen = shown.opened();
  screen.settle();
  let (menu, button) = (screen.bounds(MENU), screen.bounds(LATER));
  assert_eq!((menu.x, menu.width, menu.height), (button.x, 260.0, 96.0));
  assert_eq!(
    menu.y + menu.height,
    BOX_TOP - 8.0,
    "what is sent is to be seen meanwhile"
  );
  let lines = ["hour", "tomorrow", "another"].map(|line| screen.text(&format!("message-later-{line}")));
  assert!(
    lines[0].contains("Send in an hour") && lines[0].contains("15:20"),
    "{lines:?}"
  );
  assert!(
    lines[1].contains("Send tomorrow at 9:00") && lines[1].contains("Friday"),
    "{lines:?}"
  );
  assert!(lines[2].contains("Send at another time"), "{lines:?}");
  screen.click("message-later-hour");
  screen.settle();
  assert!(!screen.is_there(MENU));
  let in_an_hour = When {
    first: First::InMinutes(60),
    every: None,
  };
  assert_eq!(shown.taken(), [in_an_hour]);

  let mut screen = shown.opened();
  screen.click("message-later-tomorrow");
  assert_eq!(shown.taken(), [at("2026-03-13T09:00", None)]);
  assert!(!screen.is_there(MENU));
}

#[test]
fn send_later_goes_by_the_day_that_was_seen_when_midnight_comes() {
  let shown = Shown::new(None);
  let mut screen = shown.screen((700, 600), BOX_TOP);
  screen.backstage.clock.set(time("2026-03-12 23:58"), zone());
  screen.wait(Duration::from_secs(60));
  screen.click(LATER);
  screen.awaits_id(MENU);
  screen.settle();
  assert!(screen.text("message-later-hour").contains("0:59"));
  assert!(screen.text("message-later-tomorrow").contains("Friday"));
  screen.wait(Duration::from_secs(61));
  assert!(
    screen.text("message-later-tomorrow").contains("Saturday"),
    "it is Friday now"
  );
  screen.click("message-later-tomorrow");
  assert_eq!(shown.taken(), [at("2026-03-14T09:00", None)]);

  let mut screen = shown.screen((700, 600), BOX_TOP);
  screen.backstage.clock.set(time("2026-03-12 23:58"), zone());
  screen.wait(Duration::from_secs(60));
  screen.click(LATER);
  screen.click("message-later-another");
  screen.awaits_id(TIME);
  screen.settle();
  assert!(screen.text(DAY).contains("Tomorrow"));
  screen.wait(Duration::from_secs(61));
  assert!(screen.text(DAY).contains("Today"), "it is still the 13th");
  screen.click(SEND);
  assert_eq!(shown.taken(), [at("2026-03-13T09:00", None)]);
}

#[test]
fn send_later_goes_with_its_menu() {
  for is_at_another in [false, true] {
    let shown = Shown::new(None);
    let mut screen = if is_at_another {
      shown.at_another()
    } else {
      shown.opened()
    };
    shown.is_there.set(false);
    screen.settle();
    assert!(!screen.is_there(MENU) && !screen.is_there(LATER));
  }
}

#[test]
fn send_later_takes_a_day_a_time_and_how_often() {
  let shown = Shown::new(None);
  let mut screen = shown.at_another();
  let menu = screen.bounds(MENU);
  assert_eq!((menu.width, menu.height), (260.0, 205.0));
  assert_eq!(menu.y + menu.height, BOX_TOP - 8.0);
  assert_eq!(says_all(&screen), ["Tomorrow", "9:00", "Never"]);
  assert!(screen.text(SAYS).contains(ONLY_IF_ON));

  let (right, bottom) = (menu.x + menu.width, |list: &lurq::core::ElementRect| {
    list.y + list.height
  });
  for (line, list, size) in [
    (DAY, "message-later-days", (260.0, 204.0)),
    (TIME, TIMES, (160.0, 210.0)),
    (REPEAT, "message-later-repeats", (260.0, 216.0)),
  ] {
    screen.click(line);
    screen.awaits_id(list);
    screen.settle();
    let (list, line) = (screen.bounds(list), screen.bounds(line));
    assert_eq!((list.width, list.height), size);
    assert_eq!(
      (list.x + list.width, bottom(&list)),
      (right, line.y - 4.0),
      "right above its row"
    );
    screen.key("Esc");
    screen.settle();
  }
  assert_eq!(says_all(&screen), ["Tomorrow", "9:00", "Never"]);

  screen.click(DAY);
  screen.settle();
  let second = screen.text("message-later-day-2");
  assert!(second.contains("Saturday") && second.contains("14 March"), "{second}");
  screen.key("Esc");
  picks(&mut screen, "day", "day-2");
  assert!(
    !screen.is_there("message-later-days") && screen.is_there(TIME),
    "the page stays"
  );
  picks_a_time(&mut screen, (18, 30));
  picks(&mut screen, "repeat", "every-weekday");
  assert_eq!(says_all(&screen), ["Saturday", "18:30", "Every weekday"]);
  screen.click(SEND);
  screen.settle();
  assert_eq!(shown.taken(), [at("2026-03-14T18:30", Some(Every::Weekday))]);
  assert!(!screen.is_there(MENU));

  screen.click(LATER);
  screen.awaits_id(MENU);
  assert!(
    screen.is_there("message-later-another"),
    "it opens again as it was at first"
  );
}

#[test]
fn send_later_repeats_as_often_as_one_has_chosen() {
  for (choice, says_so, every) in [
    ("never", "Never", None),
    ("every-day", "Every day", Some(Every::Day)),
    ("every-weekday", "Every weekday", Some(Every::Weekday)),
    ("every-120", "Every 2 hours", Some(Every::Minutes(120))),
    ("every-60", "Every hour", Some(Every::Minutes(60))),
    ("every-30", "Every 30 minutes", Some(Every::Minutes(30))),
    ("every-10", "Every 10 minutes", Some(Every::Minutes(10))),
  ] {
    let shown = Shown::new(None);
    let mut screen = shown.at_another();
    screen.click(REPEAT);
    screen.settle();
    let choices = screen
      .ids("message-later-every-")
      .into_iter()
      .filter(|id| !id.ends_with("-label"));
    assert_eq!(choices.count(), 6);
    screen.click(&format!("message-later-{choice}"));
    screen.settle();
    assert_eq!(says(&screen, REPEAT), says_so);
    // Straight after the choice, for what stood under Repeat has been dropped by that before.
    screen.click(SEND);
    assert_eq!(shown.taken(), [at("2026-03-13T09:00", every)], "{choice}");
  }
}

#[test]
fn send_later_lets_nobody_choose_what_is_over() {
  let shown = Shown::new(None);
  let mut screen = shown.at_another();
  picks(&mut screen, "day", "day-0");
  assert_eq!(says_all(&screen), ["Today", "14:25", "Never"], "9:00 is over");
  screen.click(TIME);
  screen.settle();
  for (id, expected) in [(hour(9), true), (hour(13), true), (minute(20), true)] {
    assert_eq!(takes_no_press(&mut screen, &id), expected, "{id}");
  }
  screen.click(&hour(18));
  screen.settle();
  assert_eq!(says(&screen, TIME), "18:25");
  screen.click(&minute(0));
  screen.settle();
  assert_eq!(says(&screen, TIME), "18:00");
  screen.click(TIME);
  screen.settle();
  screen.click(&hour(14));
  screen.settle();
  assert_eq!(says(&screen, TIME), "14:25", "14:00 is over");
  screen.key("Esc");
  screen.settle();
  assert!(!screen.is_there(TIMES) && screen.is_there(MENU));
  assert_eq!(says(&screen, TIME), "14:25", "it keeps what was taken");
  picks(&mut screen, "day", "day-1");
  assert_eq!(says(&screen, TIME), "14:25");
  screen.click(SEND);
  assert_eq!(shown.taken(), [at("2026-03-13T14:25", None)]);
}

#[test]
fn send_later_says_when_its_time_is_over_and_does_not_send() {
  let shown = Shown::new(None);
  let mut screen = shown.at_another();
  picks(&mut screen, "day", "day-0");
  assert!(screen.text(SAYS).contains(ONLY_IF_ON));
  screen.click(TIME);
  screen.settle();
  screen.wait(Duration::from_secs(5 * 60));
  assert_eq!(screen.said(&minute(25), "a11y_disabled").as_deref(), Some("true"));
  assert_eq!(screen.said(&minute(30), "a11y_disabled").as_deref(), Some("false"));
  screen.key("Esc");
  screen.settle();
  assert!(screen.text(SAYS).contains("Today at 14:25 is over."));
  let height = screen.bounds(MENU).height;
  assert_eq!(height, 205.0);
  screen.click(SEND);
  assert_eq!(shown.taken(), []);
  screen.leave();
  screen.picture("send-later-over");

  picks(&mut screen, "repeat", "every-day");
  assert_eq!(says_all(&screen), ["Today", "14:25", "Every day"]);
  assert!(screen.text(SAYS).contains("Today at 14:25 is over."));
  picks(&mut screen, "day", "day-0");
  assert_eq!(says_all(&screen), ["Today", "14:30", "Every day"]);
  screen.click(SEND);
  assert_eq!(shown.taken(), [at("2026-03-12T14:30", Some(Every::Day))]);
}

#[test]
fn send_later_looks_at_the_clock_once_more_as_one_sends() {
  let shown = Shown::new(None);
  // The window hears of the next minute at 14:21, and of nothing that is set by hand before.
  let mut screen = shown.screen((700, 600), BOX_TOP);
  let is_set = |screen: &Screen, now: &str| screen.backstage.clock.set(time(&format!("2026-03-12 {now}")), zone());
  is_set(&screen, "10:10");
  screen.click(LATER);
  screen.click("message-later-another");
  screen.settle();
  picks(&mut screen, "day", "day-0");
  assert_eq!(says_all(&screen), ["Today", "10:15", "Never"]);
  is_set(&screen, "12:10");
  assert!(screen.text(SAYS).contains(ONLY_IF_ON));
  screen.click(SEND);
  screen.settle();
  assert_eq!(shown.taken(), []);
  assert!(screen.text(SAYS).contains("Today at 10:15 is over."));
  screen.click(TIME);
  screen.settle();
  assert!(takes_no_press(&mut screen, &hour(11)));
  screen.click(&hour(12));
  screen.settle();
  assert_eq!(says(&screen, TIME), "12:15");
  is_set(&screen, "12:41");
  screen.click(&minute(30));
  screen.settle();
  assert_eq!(says(&screen, TIME), "12:45", "12:30 has just gone by");
}

#[test]
fn send_later_cannot_choose_today_in_its_last_five_minutes() {
  for (now, is_there) in [("23:54", true), ("23:55", false), ("23:59", false)] {
    let shown = Shown::new(None);
    let mut screen = shown.screen((700, 600), BOX_TOP);
    screen.backstage.clock.set(time(&format!("2026-03-12 {now}")), zone());
    screen.click(LATER);
    screen.click("message-later-another");
    screen.settle();
    screen.click(DAY);
    screen.settle();
    assert_eq!(!takes_no_press(&mut screen, "message-later-day-0"), is_there, "{now}");
    if is_there {
      assert_eq!(says_all(&screen), ["Today", "23:55", "Never"]);
      screen.click(TIME);
      screen.settle();
      assert!(screen.in_view(&hour(23)) && screen.in_view(&minute(55)));
      assert!(takes_no_press(&mut screen, &hour(22)) && takes_no_press(&mut screen, &minute(50)));
    }
  }
}

#[test]
fn send_later_names_the_day_that_is_over_at_midnight() {
  let shown = Shown::new(None);
  let mut screen = shown.screen((700, 600), BOX_TOP);
  screen.backstage.clock.set(time("2026-03-12 23:53"), zone());
  screen.click(LATER);
  screen.click("message-later-another");
  screen.settle();
  picks(&mut screen, "day", "day-0");
  assert_eq!(says_all(&screen), ["Today", "23:55", "Never"]);
  screen.click(DAY);
  screen.settle();
  screen.wait(Duration::from_secs(8 * 60));
  assert_eq!(says(&screen, DAY), "12 March");
  assert!(screen.text(SAYS).contains("12 March at 23:55 is over."));
  assert!(screen.text("message-later-day-0").contains("13 March"));
  assert!(
    takes_no_press(&mut screen, "message-later-day--1"),
    "it stands there still"
  );
  screen.click("message-later-day-0");
  screen.settle();
  assert_eq!(says_all(&screen), ["Today", "23:55", "Never"]);
  screen.click(SEND);
  assert_eq!(shown.taken(), [at("2026-03-13T23:55", None)]);
}

#[test]
fn send_later_is_used_by_keyboard() {
  let shown = Shown::new(None);
  let mut screen = shown.screen((700, 600), BOX_TOP);
  let presses = |screen: &mut Screen, keys: &[&str]| {
    for key in keys {
      screen.key(key);
      screen.settle();
    }
  };
  screen.click("words");
  presses(&mut screen, &["Tab", "Enter", "Down", "Down", "Enter"]);
  assert_eq!(screen.focus().as_deref(), Some(DAY));
  presses(&mut screen, &["Enter", "Down", "Enter"]);
  assert!(!screen.is_there("message-later-days"));
  assert_eq!(says(&screen, DAY), "Saturday");
  assert_eq!(screen.focus().as_deref(), Some(DAY), "it goes on where it was");
  presses(&mut screen, &["Down", "Enter", "1", "8", "Enter", "3", "0", "Enter"]);
  assert!(!screen.is_there(TIMES));
  assert_eq!(says(&screen, TIME), "18:30");
  assert_eq!(screen.focus().as_deref(), Some(TIME));
  presses(&mut screen, &["Down", "Down"]);
  assert_eq!(screen.focus().as_deref(), Some(SEND));
  presses(&mut screen, &["Enter"]);
  assert_eq!(shown.taken(), [at("2026-03-14T18:30", None)]);

  assert_eq!(screen.focus().as_deref(), Some(LATER));
  presses(&mut screen, &["Enter", "Up", "Enter", "Down", "Enter", "Right", "Down"]);
  assert!(screen.is_there(TIMES));
  presses(&mut screen, &["Esc"]);
  assert!(!screen.is_there(TIMES) && screen.is_there(MENU));
  assert_eq!(screen.focus().as_deref(), Some(TIME));
  presses(&mut screen, &["Esc"]);
  assert!(!screen.is_there(MENU));
}

#[test]
fn send_later_keeps_what_was_chosen_when_one_goes_on_with_tab() {
  let shown = Shown::new(None);
  let mut screen = shown.at_another();
  assert_eq!(screen.focus().as_deref(), Some(DAY));
  let mut goes = |key: &str, to: &str| {
    screen.key(key);
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some(to), "{key}");
    assert!(screen.is_there(MENU));
  };
  for to in [TIME, REPEAT, SEND, "message-later-back", DAY, TIME] {
    goes("Tab", to);
  }
  for to in [DAY, "message-later-back", SEND, REPEAT, TIME] {
    goes("Shift+Tab", to);
  }
  for key in ["Enter", "1", "8", "Enter"] {
    screen.key(key);
    screen.settle();
  }
  assert!(screen.is_there(TIMES));
  let mut goes = |key: &str, list: &str, to: &str| {
    screen.key(key);
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some(to), "{key} in {list}");
    assert!(!screen.is_there(list) && screen.is_there(MENU));
    screen.key("Enter");
    screen.settle();
  };
  goes("Tab", TIMES, REPEAT);
  goes("Shift+Tab", "message-later-repeats", TIME);
  goes("Shift+Tab", TIMES, DAY);
  goes("Tab", "message-later-days", TIME);
  screen.key("Esc");
  screen.settle();
  assert_eq!(says_all(&screen), ["Tomorrow", "18:00", "Never"]);

  let (page, words) = (screen.bounds(SAYS), screen.bounds("words"));
  screen.click_at(
    page.center().0,
    page.center().1,
    lurq::app::events::MouseButton::Left,
    1,
  );
  screen.key("Tab");
  assert_eq!(
    screen.focus().as_deref(),
    Some(REPEAT),
    "a press on what is no row leaves it there"
  );
  assert_eq!(screen.bounds("words").y, words.y);
  screen.key("Tab");
  screen.key("Enter");
  assert_eq!(shown.taken(), [at("2026-03-13T18:00", None)]);
}

#[test]
fn send_later_takes_a_number_that_is_typed_when_one_goes_on() {
  let opened = |shown: &Shown| {
    let mut screen = shown.at_another();
    screen.click(TIME);
    screen.awaits_id(TIMES);
    screen.settle();
    screen.key("1");
    screen.key("8");
    screen
  };
  for (key, to) in [("Tab", REPEAT), ("Shift+Tab", DAY)] {
    let shown = Shown::new(None);
    let mut screen = opened(&shown);
    screen.key(key);
    screen.settle();
    assert!(!screen.is_there(TIMES));
    assert_eq!(screen.focus().as_deref(), Some(to), "{key}");
    assert_eq!(says_all(&screen), ["Tomorrow", "18:00", "Never"], "{key}");
    screen.click(SEND);
    assert_eq!(shown.taken(), [at("2026-03-13T18:00", None)], "{key}");
  }

  let shown = Shown::new(None);
  let mut screen = opened(&shown);
  screen.click(SEND);
  assert_eq!(
    shown.taken(),
    [at("2026-03-13T18:00", None)],
    "straight after the digits"
  );

  let mut screen = opened(&shown);
  screen.click(REPEAT);
  screen.settle();
  assert!(screen.is_there("message-later-repeats"));
  assert_eq!(says(&screen, TIME), "18:00");

  let mut screen = opened(&shown);
  screen.key("Esc");
  screen.settle();
  assert!(!screen.is_there(TIMES) && screen.is_there(MENU));
  assert_eq!(says(&screen, TIME), "9:00", "nobody has taken it");

  let mut screen = opened(&shown);
  shown.is_there.set(false);
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("words"));
  assert_eq!(shown.taken(), []);
}

const DAYS: &str = "message-later-days";
const REPEATS: &str = "message-later-repeats";

fn presses_keys(screen: &mut Screen, keys: &str) {
  for key in keys.split(' ') {
    screen.key(key);
    screen.settle();
  }
}

#[test]
fn send_later_takes_what_the_arrows_have_gone_to_when_one_goes_on_with_tab() {
  for (line, list, keys, to, expected) in [
    (DAY, DAYS, "Down Tab", TIME, ["Saturday", "9:00", "Never"]),
    (
      DAY,
      DAYS,
      "Down Shift+Tab",
      "message-later-back",
      ["Saturday", "9:00", "Never"],
    ),
    (DAY, DAYS, "Down Down Up Tab", TIME, ["Saturday", "9:00", "Never"]),
    (DAY, DAYS, "M Tab", TIME, ["Monday", "9:00", "Never"]),
    (DAY, DAYS, "Tab", TIME, ["Tomorrow", "9:00", "Never"]),
    (TIME, TIMES, "Down Tab", REPEAT, ["Tomorrow", "10:00", "Never"]),
    (TIME, TIMES, "Down Shift+Tab", DAY, ["Tomorrow", "10:00", "Never"]),
    (REPEAT, REPEATS, "Down Tab", SEND, ["Tomorrow", "9:00", "Every day"]),
    (
      REPEAT,
      REPEATS,
      "End Shift+Tab",
      TIME,
      ["Tomorrow", "9:00", "Every 10 minutes"],
    ),
  ] {
    let shown = Shown::new(None);
    let mut screen = shown.at_another();
    while screen.focus().as_deref() != Some(line) {
      screen.key("Tab");
    }
    presses_keys(&mut screen, "Enter");
    assert!(screen.is_there(list));
    presses_keys(&mut screen, keys);
    assert!(!screen.is_there(list) && screen.is_there(MENU), "{keys} in {list}");
    assert_eq!(says_all(&screen), expected, "{keys} in {list}");
    assert_eq!(screen.focus().as_deref(), Some(to), "{keys} in {list}");
    assert_eq!(shown.taken(), []);
  }
}

#[test]
fn send_later_takes_nothing_with_tab_that_only_the_pointer_has_gone_to() {
  type Goes = fn(&mut Screen);
  let all: [(&str, Goes, &str); 4] = [
    ("over it", |screen| screen.hover("message-later-day-3"), "Tomorrow"),
    (
      "over it after the arrows",
      |screen| {
        screen.key("Down");
        screen.hover("message-later-day-3");
      },
      "Tomorrow",
    ),
    (
      "over it before the arrows",
      |screen| {
        screen.hover("message-later-day-3");
        screen.key("Down");
      },
      "Monday",
    ),
    (
      "a minute later",
      |screen| {
        screen.key("Down");
        screen.wait(Duration::from_secs(60));
      },
      "Saturday",
    ),
  ];
  for (how, goes, expected) in all {
    let mut screen = Shown::new(None).at_another();
    presses_keys(&mut screen, "Enter");
    goes(&mut screen);
    screen.settle();
    screen.key("Tab");
    screen.settle();
    assert_eq!(says(&screen, DAY), expected, "{how}");
    assert_eq!(screen.focus().as_deref(), Some(TIME), "{how}");
    presses_keys(&mut screen, "Shift+Tab Enter Tab");
    assert_eq!(says(&screen, DAY), expected, "{how}, and opened once more");
  }
}

fn today_in_the_last_minutes(shown: &Shown) -> Screen {
  let mut screen = shown.screen((700, 600), BOX_TOP);
  screen.backstage.clock.set(time("2026-03-12 23:53"), zone());
  screen.click(LATER);
  screen.click("message-later-another");
  screen.settle();
  picks(&mut screen, "day", "day-0");
  assert_eq!(says_all(&screen), ["Today", "23:55", "Never"]);
  assert_eq!(screen.focus().as_deref(), Some(DAY));
  screen
}

#[test]
fn send_later_is_used_by_keyboard_when_today_is_chosen_and_over() {
  const OVER: Duration = Duration::from_secs(3 * 60);
  for is_open_before in [false, true] {
    let shown = Shown::new(None);
    let mut screen = today_in_the_last_minutes(&shown);
    if is_open_before {
      presses_keys(&mut screen, "Enter");
      assert_eq!(screen.focus().as_deref(), Some("message-later-day-0"));
    }
    screen.wait(OVER);
    if !is_open_before {
      presses_keys(&mut screen, "Enter");
    }
    assert_eq!(
      screen.focus().as_deref(),
      Some("message-later-day-1"),
      "{is_open_before}"
    );
    presses_keys(&mut screen, "Down");
    assert_eq!(screen.focus().as_deref(), Some("message-later-day-2"));
    presses_keys(&mut screen, "Esc");
    assert!(!screen.is_there(DAYS) && screen.is_there(MENU), "{is_open_before}");
    assert_eq!(screen.focus().as_deref(), Some(DAY));
    assert_eq!(says_all(&screen), ["Today", "23:55", "Never"]);

    presses_keys(&mut screen, "Enter Tab");
    assert_eq!(says(&screen, DAY), "Today", "nobody has gone to another one");
    presses_keys(&mut screen, "Shift+Tab Enter Down Up Tab");
    assert_eq!(says_all(&screen), ["Tomorrow", "23:55", "Never"]);
    screen.click(SEND);
    assert_eq!(shown.taken(), [at("2026-03-13T23:55", None)]);
  }
}

#[test]
fn send_later_says_that_today_cannot_be_chosen() {
  let mut screen = today_in_the_last_minutes(&Shown::new(None));
  presses_keys(&mut screen, "Enter");
  let mut is_off = |id: &str| screen.said(id, "a11y_disabled").as_deref() == Some("true");
  assert!(!is_off("message-later-day-0") && !is_off("message-later-day-1"));
  screen.wait(Duration::from_secs(3 * 60));
  let mut is_off = |id: &str| screen.said(id, "a11y_disabled").as_deref() == Some("true");
  assert!(is_off("message-later-day-0") && !is_off("message-later-day-1"));
}

#[test]
fn send_later_goes_round_past_what_cannot_be_pressed() {
  let mut screen = Shown::new(None).at_another();
  picks(&mut screen, "day", "day-0");
  screen.wait(Duration::from_secs(5 * 60));
  screen.click(REPEAT);
  screen.settle();
  screen.key("Tab");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("message-later-back"));
}

#[test]
fn send_later_still_hears_keys_when_the_time_goes_by_under_its_button() {
  for (key, focus) in [("Tab", Some("message-later-back")), ("Esc", None)] {
    let mut screen = Shown::new(None).at_another();
    picks(&mut screen, "day", "day-0");
    for _ in 0..3 {
      screen.key("Tab");
    }
    assert_eq!(screen.focus().as_deref(), Some(SEND));
    screen.wait(Duration::from_secs(5 * 60));
    assert!(screen.text(SAYS).contains("Today at 14:25 is over."));
    screen.key(key);
    screen.settle();
    assert_eq!(screen.is_there(MENU), focus.is_some(), "{key}");
    if focus.is_some() {
      assert_eq!(screen.focus().as_deref(), focus);
    }
  }
}

fn series(next: &str, every: Every) -> Times {
  Times {
    next: time(next),
    every: Some(every),
    clock: next[11..].to_owned(),
    end: None,
  }
}

#[test]
fn send_later_begins_with_exactly_what_an_agent_has_planned() {
  let shown = Shown::new(Some(series("2026-03-13 09:07", Every::Minutes(45))));
  let mut screen = shown.at_another();
  assert_eq!(says_all(&screen), ["Tomorrow", "9:07", "Every 45 minutes"]);
  screen.click(REPEAT);
  screen.settle();
  let lines = ["every-60", "every-45", "every-30"].map(|line| screen.bounds(&format!("message-later-{line}")).y);
  assert!(lines.is_sorted(), "{lines:?}");
  assert_eq!(
    screen.said("message-later-every-45", "a11y_checked").as_deref(),
    Some("true")
  );
  screen.hover("message-later-every-60");
  screen.settle();
  screen.picture("send-later-odd-repeat");
  screen.click("message-later-every-60");
  screen.settle();
  picks_a_time(&mut screen, (10, 7));
  assert_eq!(says_all(&screen), ["Tomorrow", "10:07", "Every hour"]);
  picks_a_time(&mut screen, (9, 5));
  picks(&mut screen, "repeat", "every-45");
  picks_a_time(&mut screen, (9, 7));
  picks(&mut screen, "day", "day-4");
  assert_eq!(
    says_all(&screen),
    ["Monday", "9:07", "Every 45 minutes"],
    "they stay until the menu closes"
  );
  screen.click(SEND);
  assert_eq!(shown.taken(), [at("2026-03-16T09:07", Some(Every::Minutes(45)))]);
}

#[test]
fn send_later_has_a_row_for_a_day_that_is_far_away() {
  let shown = Shown::new(Some(series("2027-12-28 09:00", Every::Minutes(5))));
  let mut screen = shown.at_another();
  assert_eq!(says_all(&screen), ["28 December 2027", "9:00", "Every 5 minutes"]);
  screen.click(DAY);
  screen.settle();
  let far = "message-later-day-656";
  let says_so = screen.text(far);
  assert!(
    says_so.contains("Tuesday") && says_so.contains("28 December 2027"),
    "{says_so}"
  );
  assert!(screen.in_view(far));
  screen.picture("send-later-far-day");
  screen.click("message-later-day-1");
  screen.settle();
  assert_eq!(says(&screen, DAY), "Tomorrow");
  screen.click(DAY);
  screen.settle();
  screen.click(far);
  screen.settle();
  screen.click(REPEAT);
  screen.settle();
  let last = screen.bounds("message-later-every-5");
  assert!(last.y > screen.bounds("message-later-every-10").y);
  screen.key("Esc");
  screen.settle();
  screen.click(SEND);
  assert_eq!(shown.taken(), [at("2027-12-28T09:00", Some(Every::Minutes(5)))]);
}

#[test]
fn send_later_opens_a_long_list_where_it_is_chosen() {
  let mut screen = Shown::new(None).at_another();
  picks(&mut screen, "day", "day-20");
  for _ in 0..2 {
    screen.click(DAY);
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("message-later-day-20"));
    assert!(screen.in_view("message-later-day-20"));
    screen.key("Esc");
    screen.settle();
  }
}

#[test]
fn send_later_says_a_time_that_the_clock_leaves_out_as_it_was_chosen() {
  let berlin = jiff::tz::TimeZone::get("Europe/Berlin").unwrap();
  let shown = Shown::new(None);
  let mut screen = shown.screen((700, 600), BOX_TOP);
  let evening = "2026-03-28T20:00:00[Europe/Berlin]"
    .parse::<jiff::ZonedDateTime>()
    .unwrap();
  let evening = evening.timestamp().as_millisecond().try_into().unwrap();
  screen.backstage.clock.set(evening, berlin);
  screen.click(LATER);
  screen.click("message-later-another");
  screen.settle();
  picks_a_time(&mut screen, (2, 30));
  assert_eq!(says_all(&screen), ["Tomorrow", "2:30", "Never"]);
  assert!(screen.text(SAYS).contains(ONLY_IF_ON));
  screen.click(SEND);
  assert_eq!(shown.taken(), [at("2026-03-29T02:30", None)]);
}

#[test]
fn send_later_fits_into_a_small_window_at_every_size_of_the_text() {
  for scale in [1.0, 1.5, 2.0] {
    let (side, top) = (480.0 * scale, 340.0);
    let shown = Shown::new(None);
    let mut screen = shown.screen((side as u32, side as u32), top);
    screen.scale(scale);
    screen.settle();
    let presses = |screen: &mut Screen, id: &str| {
      let (x, y) = screen.bounds(id).center();
      screen.click_at(x * scale, y * scale, lurq::app::events::MouseButton::Left, 1);
      screen.settle();
    };
    presses(&mut screen, LATER);
    presses(&mut screen, "message-later-another");
    picks_nothing(&mut screen, &presses);
    presses(&mut screen, TIME);
    if scale != 1.5 {
      screen.leave();
      screen.picture(&format!("send-later-small-{}", scale * 100.0));
    }
  }
}

fn picks_nothing(screen: &mut Screen, presses: &impl Fn(&mut Screen, &str)) {
  for (line, list, chosen) in [
    (DAY, "message-later-days", "message-later-day-1".to_owned()),
    (TIME, TIMES, hour(9)),
    (REPEAT, "message-later-repeats", "message-later-never".to_owned()),
  ] {
    presses(screen, line);
    let (own, row) = (screen.bounds(list), screen.bounds(line));
    assert!(own.y >= 8.0 && own.height >= 120.0, "{own:?}");
    assert_eq!(own.y + own.height, row.y - 4.0, "{list}");
    assert!(screen.in_view(&chosen), "{chosen}");
    assert_eq!(screen.sticks_out_of(list), [""; 0]);
    screen.key("Esc");
    screen.settle();
  }
}

#[test]
fn send_later_opens_a_list_below_its_row_where_hardly_any_fits_above() {
  let mut screen = Shown::new(None).screen((400, 300), 220.0);
  screen.click(LATER);
  screen.click("message-later-another");
  screen.awaits_id(TIME);
  screen.settle();
  for (line, list, chosen) in [
    (DAY, "message-later-days", "message-later-day-1".to_owned()),
    (TIME, TIMES, hour(9)),
  ] {
    screen.click(line);
    screen.settle();
    let (own, row) = (screen.bounds(list), screen.bounds(line));
    assert!(row.y - 4.0 - 8.0 < 120.0, "{row:?}");
    assert_eq!(own.y, row.y + row.height + 4.0, "{list}");
    assert!(own.y + own.height <= 292.0, "{own:?}");
    assert!(screen.in_view(&chosen), "{chosen}");
    screen.key("Esc");
    screen.settle();
  }
}

#[test]
fn send_later_stays_in_a_low_window_and_goes_with_its_button() {
  let shown = Shown::new(None);
  let mut screen = shown.screen((400, 420), 200.0);
  screen.click(LATER);
  screen.click("message-later-another");
  screen.awaits_id(TIME);
  screen.settle();
  let menu = screen.bounds(MENU);
  assert!(menu.y >= 0.0 && menu.y + menu.height <= 420.0, "{menu:?}");
  assert_eq!(menu.height, 205.0);

  let mut screen = shown.at_another();
  screen.click(TIME);
  screen.settle();
  screen.resize(420, 560);
  screen.settle();
  let (list, row, menu) = (screen.bounds(TIMES), screen.bounds(TIME), screen.bounds(MENU));
  assert_eq!(
    (list.x + list.width, list.y + list.height),
    (menu.x + menu.width, row.y - 4.0)
  );
  screen.click(&hour(10));
  screen.settle();
  assert_eq!(says(&screen, TIME), "10:00");
}
