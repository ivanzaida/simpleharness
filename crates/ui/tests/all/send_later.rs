use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::components::{Column, Row, TextInput};
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use simpleharness_link::later::{Every, First, Times, When};
use simpleharness_link::settings::Theme;
use simpleharness_ui::screen::{time, zone};
use simpleharness_ui::send_later::SendLater;
use simpleharness_ui::theme::Shade;

use crate::controls::Paper;
use crate::support::Screen;

const LATER: &str = "message-later";
const MENU: &str = "message-later-menu";
const TIME: &str = "message-later-time";
const SEND: &str = "message-later-send";
const SAYS: &str = "message-later-says";
const NO_TIME: &str = "This is no time. Write it like 9:00 or 18:30.";
const ONLY_IF_ON: &str = "Sent only if this computer is on.";
const SETTLES: Duration = Duration::from_secs(1);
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
    let (words, field) = (Signal::new("Look at the log.".to_owned()), ElementRef::new());
    let mut screen = Screen::of(size, move |_| {
      let later = SendLater {
        id: LATER.into(),
        above: above.clone(),
        then: field.clone(),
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
            .child(
              TextInput::new(words.clone())
                .tab_index(0)
                .ref_element(field.clone())
                .id("words"),
            )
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

fn types(screen: &mut Screen, text: &str) {
  screen.click(TIME);
  screen.key("Ctrl+A");
  screen.write(text);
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
  assert!(screen.text("message-later-day").contains("Tomorrow"));
  screen.wait(Duration::from_secs(61));
  assert!(
    screen.text("message-later-day").contains("Today"),
    "it is still the 13th"
  );
  screen.click(SEND);
  assert_eq!(shown.taken(), [at("2026-03-13T09:00", None)]);
}

#[test]
fn send_later_takes_a_day_a_time_and_how_often() {
  let shown = Shown::new(None);
  let mut screen = shown.at_another();
  let menu = screen.bounds(MENU);
  assert_eq!((menu.width, menu.height), (260.0, 205.0));
  assert_eq!(menu.y + menu.height, BOX_TOP - 8.0);
  assert_eq!(screen.focus().as_deref(), Some(TIME), "one can write at once");
  assert_eq!(screen.value(TIME), "9:00");
  assert!(screen.text(SAYS).contains(ONLY_IF_ON));
  let page = screen.text(MENU);
  assert!(page.contains("Tomorrow") && page.contains("Never"), "{page}");

  screen.click("message-later-day");
  screen.awaits_id("message-later-days");
  screen.settle();
  let days = screen.bounds("message-later-days");
  assert_eq!((days.x, days.width, days.height), (menu.x, 260.0, 232.0));
  assert_eq!(days.y + days.height, menu.y - 4.0);
  let second = screen.text("message-later-day-2");
  assert!(second.contains("Saturday") && second.contains("14 March"), "{second}");
  screen.click("message-later-day-2");
  screen.settle();
  assert!(
    !screen.is_there("message-later-days") && screen.is_there(TIME),
    "the page stays"
  );
  assert!(screen.text("message-later-day").contains("Saturday"));

  screen.write("18:30");
  assert_eq!(screen.value(TIME), "9:00", "the focus is on the line of the day");
  types(&mut screen, "18:30");
  picks(&mut screen, "repeat", "every-weekday");
  assert!(screen.text("message-later-repeat").contains("Every weekday"));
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
fn send_later_says_what_cannot_be_once_somebody_has_stopped_typing() {
  let shown = Shown::new(None);
  let mut screen = Paper(shown.at_another());
  screen.hold_still();
  types(&mut screen, "25:00");
  assert!(screen.text(SAYS).contains(ONLY_IF_ON), "who types is not interrupted");
  screen.wait(SETTLES);
  assert!(screen.text(SAYS).contains(NO_TIME));
  assert_eq!(screen.edge(TIME), Some(Shade::Attention.value(Theme::Dark)));
  screen.click(SEND);
  screen.click(TIME);
  screen.key("Enter");
  assert_eq!(shown.taken(), []);

  picks(&mut screen, "day", "day-0");
  for (typed, over) in [
    ("9", "Today at 9:00 is over. It is 14:20."),
    ("14:20", "Today at 14:20 is over. It is 14:20."),
  ] {
    types(&mut screen, typed);
    screen.wait(SETTLES);
    assert!(screen.text(SAYS).contains(over), "{typed}: {}", screen.text(SAYS));
  }
  types(&mut screen, "14:21");
  screen.wait(SETTLES);
  assert!(screen.text(SAYS).contains(ONLY_IF_ON));
  screen.wait(Duration::from_secs(60));
  assert!(
    screen.text(SAYS).contains("Today at 14:21 is over. It is 14:21."),
    "{}",
    screen.text(SAYS)
  );

  types(&mut screen, "21:5");
  screen.click("message-later-repeat");
  screen.settle();
  screen.key("Escape");
  screen.settle();
  assert!(screen.text(SAYS).contains(NO_TIME), "05 or 50?");
  types(&mut screen, "9 pm");
  screen.key("Enter");
  assert_eq!(shown.taken(), [at("2026-03-12T21:00", None)]);
}

#[test]
fn send_later_is_orange_where_something_cannot_be() {
  for (day, typed, picture) in [
    ("day-1", "25:00", "send-later-no-time"),
    ("day-0", "9:00", "send-later-over"),
  ] {
    let mut screen = Shown::new(None).at_another();
    picks(&mut screen, "day", day);
    types(&mut screen, typed);
    screen.wait(SETTLES);
    assert!(!screen.text(SAYS).contains(ONLY_IF_ON));
    screen.leave();
    screen.picture(picture);
  }
}

#[test]
fn send_later_writes_a_time_out_when_it_is_left() {
  for (typed, written) in [
    ("9", "9:00"),
    ("9.00", "9:00"),
    ("1830", "18:30"),
    ("9:30 pm", "21:30"),
    ("21:5", "21:5"),
  ] {
    let mut screen = Shown::new(None).at_another();
    types(&mut screen, typed);
    assert_eq!(screen.value(TIME), typed);
    screen.click("message-later-repeat");
    screen.settle();
    screen.key("Escape");
    screen.settle();
    assert_eq!(screen.value(TIME), written);
  }
}

#[test]
fn send_later_repeats_every_so_many_minutes_five_at_least() {
  let shown = Shown::new(None);
  let mut screen = shown.at_another();
  screen.click("message-later-repeat");
  screen.awaits_id("message-later-minutes");
  screen.settle();
  assert_eq!(screen.value("message-later-minutes"), "30");
  screen.click("message-later-minutes");
  screen.key("Ctrl+A");
  screen.write("x2-");
  assert_eq!(screen.value("message-later-minutes"), "30", "only numbers are taken");
  screen.write("2");
  screen.wait(SETTLES);
  assert!(screen.shows("Five minutes at least."));
  screen.picture("send-later-too-often");
  screen.key("Enter");
  assert!(screen.is_there("message-later-minutes"));
  screen.write("0");
  screen.key("Enter");
  screen.settle();
  assert!(!screen.is_there("message-later-minutes") && screen.is_there(TIME));
  assert!(screen.text("message-later-repeat").contains("Every 20 minutes"));
  screen.click(SEND);
  assert_eq!(shown.taken(), [at("2026-03-13T09:00", Some(Every::Minutes(20)))]);

  let mut screen = shown.at_another();
  screen.click("message-later-repeat");
  screen.awaits_id("message-later-every-so-many");
  screen.settle();
  let row = screen.bounds("message-later-every-so-many");
  screen.click_at(
    row.x + row.width - 12.0,
    row.center().1,
    lurq::app::events::MouseButton::Left,
    1,
  );
  screen.settle();
  assert!(screen.text("message-later-repeat").contains("Every 30 minutes"));
}

#[test]
fn send_later_is_used_by_keyboard() {
  let shown = Shown::new(None);
  let mut screen = shown.screen((700, 600), BOX_TOP);
  screen.click("words");
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some(LATER));
  screen.key("Enter");
  screen.awaits_id(MENU);
  screen.settle();
  for _ in 0..2 {
    screen.key("ArrowDown");
  }
  screen.key("Enter");
  screen.awaits_id(TIME);
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some(TIME));
  screen.write("7");
  screen.key("ArrowUp");
  assert_eq!(screen.focus().as_deref(), Some("message-later-day"));
  screen.key("Enter");
  screen.awaits_id("message-later-days");
  screen.settle();
  screen.key("ArrowDown");
  screen.key("Enter");
  screen.settle();
  assert!(!screen.is_there("message-later-days"));
  assert!(screen.text("message-later-day").contains("Saturday"));
  assert_eq!(
    screen.focus().as_deref(),
    Some("message-later-day"),
    "it goes on where it was"
  );
  for _ in 0..3 {
    screen.key("ArrowDown");
  }
  assert_eq!(screen.focus().as_deref(), Some(SEND));
  screen.key("Enter");
  assert_eq!(shown.taken(), [at("2026-03-14T07:00", None)]);

  screen.settle();
  screen.key("Tab");
  screen.click("words");
  screen.click(LATER);
  screen.awaits_id(MENU);
  screen.settle();
  screen.key("Escape");
  screen.settle();
  assert!(!screen.is_there(MENU));
}

#[test]
fn send_later_begins_with_the_time_of_a_message_that_is_planned() {
  let series = Times {
    next: time("2026-03-13 08:05"),
    every: Some(Every::Minutes(45)),
    clock: "08:05".to_owned(),
    end: None,
  };
  let shown = Shown::new(Some(series));
  let mut screen = shown.at_another();
  assert_eq!(screen.value(TIME), "8:05");
  assert!(screen.text("message-later-repeat").contains("Every 45 minutes"));
  screen.click(SEND);
  assert_eq!(shown.taken(), [at("2026-03-13T08:05", Some(Every::Minutes(45)))]);
}

#[test]
fn send_later_goes_with_its_menu_and_leaves_the_focus_to_the_words() {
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
    assert_eq!(screen.focus().as_deref(), Some("words"));
  }
}

#[test]
fn send_later_stays_in_a_low_window() {
  let shown = Shown::new(None);
  let mut screen = shown.screen((400, 420), 200.0);
  screen.click(LATER);
  screen.click("message-later-another");
  screen.awaits_id(TIME);
  screen.settle();
  let menu = screen.bounds(MENU);
  assert!(menu.y >= 0.0 && menu.y + menu.height <= 420.0, "{menu:?}");
  assert_eq!(menu.height, 205.0);
}
