use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::MouseButton;
use lurq::components::{Column, Row};
use lurq::core::{ElementRect, Signal};
use lurq::layout::render_list::RenderList;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::settings::Theme;
use simpleharness_ui::controls::{plain, quiet, scroll};
use simpleharness_ui::dialog::dialog;
use simpleharness_ui::dialogs::{Dialog, Dialogs, Opened};
use simpleharness_ui::keys::{Listening, on_page};
use simpleharness_ui::motion::{GOES, LINE_GROWS};
use simpleharness_ui::picture::{Got, Large, over};
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::theme::Shade;
use simpleharness_ui::theme::height::TITLE_BAR;
use simpleharness_ui::window::{Around, chrome, title_bar};

use crate::parts::{alone, drawn, image};
use crate::support::Screen;

const SIZE: (u32, u32) = (1536, 900);
const BELOW_THE_BAR: f32 = TITLE_BAR + 36.0 + 12.0;
const MARGIN: f32 = 32.0;
const LONGER_THAN_A_MOMENT: Duration = Duration::from_secs(1);

#[derive(Clone)]
struct Message {
  pictures: Signal<Arc<[Large]>>,
  first: usize,
  shown: Signal<Vec<usize>>,
  page_heard: Signal<Vec<&'static str>>,
}

impl PartialEq for Message {
  fn eq(&self, other: &Self) -> bool {
    self.pictures.id() == other.pictures.id()
  }
}

impl Message {
  fn of(pictures: impl IntoIterator<Item = Got>, first: usize) -> Self {
    let all = pictures.into_iter().enumerate().map(|(at, got)| Large {
      label: format!("Picture {}", at + 1),
      got,
    });
    Self {
      pictures: Signal::new(all.collect()),
      first,
      shown: Signal::new(Vec::new()),
      page_heard: Signal::new(Vec::new()),
    }
  }

  fn change(&self, at: usize, change: impl FnOnce(&mut Large)) {
    let mut all = self.pictures.get_untracked().to_vec();
    change(&mut all[at]);
    self.pictures.set(all.into());
  }

  fn opened(&self, size: (u32, u32)) -> Screen<Asks> {
    let mut screen = self.window(size);
    screen.click("open");
    screen.settle();
    screen
  }

  fn window(&self, size: (u32, u32)) -> Screen<Asks> {
    Screen::of_window::<Window>(Theme::Dark, size, |around| Shown {
      around,
      message: self.clone(),
    })
  }
}

#[derive(Clone, PartialEq)]
enum Asks {
  Pictures(Message),
  Closing,
}

impl Dialog for Asks {
  fn draw(ctx: &mut Ctx, opened: Opened<Self>) -> Element {
    match opened.dialog().clone() {
      Self::Pictures(message) => ctx.mount_keyed::<OverThePage>(&opened.number().to_string(), (opened, message)),
      Self::Closing => dialog(ctx, &opened, "Close anyway?")
        .child(quiet("Stay").id("stay"))
        .into(),
    }
  }
}

struct OverThePage {
  on_shown: Arc<dyn Fn(usize) + Send + Sync>,
}

impl Component for OverThePage {
  type Props = (Opened<Asks>, Message);

  fn create(ctx: &mut Ctx) -> Self {
    let shown = ctx.props::<Self::Props>().1.shown.clone();
    Self {
      on_shown: Arc::new(move |at| shown.update(|shown| shown.push(at))),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (opened, message) = ctx.props::<Self::Props>().clone();
    over(&opened, message.pictures.get(), message.first, self.on_shown.clone())
  }
}

#[derive(Clone)]
struct Shown {
  around: Around<Asks>,
  message: Message,
}

impl PartialEq for Shown {
  fn eq(&self, other: &Self) -> bool {
    self.message == other.message
  }
}

struct Window {
  shown: Shown,
  _hears: Vec<Listening>,
}

impl Component for Window {
  type Props = Shown;

  fn create(ctx: &mut Ctx) -> Self {
    let shown = ctx.props::<Shown>().clone();
    shown.around.provide(ctx);
    let hears = ["Esc", "Enter", "Left", "Right", "Space"].map(|key| {
      let heard = shown.message.page_heard.clone();
      on_page(ctx, key, move || {
        heard.update(|heard| heard.push(key));
        true
      })
    });
    Self {
      shown,
      _hears: hears.into(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Shown { around, message } = &self.shown;
    around.window(ctx, chrome(title_bar::<Asks>(Row::new())), |ctx| {
      let (dialogs, message) = (Dialogs::<Asks>::of(ctx), message.clone());
      let lines = (0..100).map(|line| plain(&format!("Line {line}")).id(format!("line-{line}")));
      Column::new()
        .size(SIZE.0 as f32, 400.0)
        .child(quiet("Before").id("before"))
        .child(
          quiet("Open")
            .id("open")
            .on_click(move |_| dialogs.open(Asks::Pictures(message.clone()))),
        )
        .child(
          scroll(Column::new().with_children(lines))
            .label("Lines")
            .height(Dimension::Pct(100.0)),
        )
        .into()
    })
  }
}

fn there(width: u32, height: u32) -> Got {
  Got::There(image(&drawn(width, height, 0x55)))
}

fn is_open(screen: &Screen<Asks>) -> bool {
  screen.dialogs.is_open() && screen.is_there("picture-over")
}

fn bar(screen: &mut Screen<Asks>) -> ElementRect {
  let close = screen.bounds("picture-over-close");
  let begins = match screen.is_there("picture-over-before") {
    true => screen.bounds("picture-over-before"),
    false => close,
  };
  ElementRect {
    x: begins.x - 4.0,
    y: begins.y - 4.0,
    width: close.x + close.width - begins.x + 8.0,
    height: close.height + 8.0,
    ..begins
  }
}

fn is_near(is: f32, should_be: f32) -> bool {
  (is - should_be).abs() < 0.51
}

#[track_caller]
fn assert_stands(is: ElementRect, (x, y, width, height): (f32, f32, f32, f32)) {
  let pairs = [(is.x, x), (is.y, y), (is.width, width), (is.height, height)];
  assert!(pairs.iter().all(|(is, should_be)| is_near(*is, *should_be)), "{is:?}");
}

/// Without those of the page, which lie below its shade.
fn thumbs(list: &RenderList) -> usize {
  let [scrim, thumb] = [Shade::Scrim, Shade::Edge].map(|shade| shade.value(Theme::Dark));
  let mut rects = list.rects.iter();
  let shade = rects.find(|rect| rect.color == scrim && rect.y == TITLE_BAR);
  let shade = shade.expect("the page is dimmed").order;
  let over_it = list.rects.iter().filter(|rect| rect.order > shade);
  over_it.filter(|rect| rect.color == thumb).count()
}

#[test]
fn pictures_stand_below_the_title_bar_and_are_whole() {
  let _alone = alone();
  let message = Message::of([there(1280, 800), there(960, 1280)], 1);
  let mut screen = message.opened(SIZE);
  let bar_is = bar(&mut screen);
  assert_stands(bar_is, (768.0 - 67.0, TITLE_BAR, 134.0, 36.0));
  let high = 900.0 - BELOW_THE_BAR - MARGIN;
  let wide = high * 960.0 / 1280.0;
  let picture = screen.bounds("picture-over-2-pixels");
  assert_stands(picture, (768.0 - wide / 2.0, BELOW_THE_BAR, wide, high));
  assert!(screen.shows("2 of 2"));

  for (width, height) in [(720, 480), (900, 600), SIZE] {
    screen.resize(width, height);
    screen.settle();
    for (key, id, ratio) in [
      ("Left", "picture-over-1-pixels", 1280.0 / 800.0),
      ("Right", "picture-over-2-pixels", 960.0 / 1280.0),
    ] {
      screen.key(key);
      screen.settle();
      let (width, height) = (width as f32, height as f32);
      let picture = screen.bounds(id);
      assert!(is_near(picture.width, picture.height * ratio), "{picture:?}");
      let room = (width - 2.0 * MARGIN, height - BELOW_THE_BAR - MARGIN);
      assert!(
        is_near(picture.width, room.0) && picture.height <= room.1 || is_near(picture.height, room.1),
        "{picture:?} in {width} x {height}"
      );
      assert!(is_near(picture.x + picture.width / 2.0, width / 2.0), "{picture:?}");
      assert!(picture.y >= BELOW_THE_BAR - 0.5 && picture.y + picture.height <= height - MARGIN + 0.5);
      assert_eq!(screen.sticks_out_of("picture-over"), [""; 0]);
    }
  }
}

#[test]
fn pictures_that_are_whole_have_no_scroll_bar() {
  let _alone = alone();
  let mut screen = Message::of([there(1280, 800), there(2560, 1440)], 0).opened((900, 600));
  screen.hold_still();
  assert_eq!(thumbs(&screen.drawn()), 0, "900 x 600");
  // At twenty of these heights, 525 the first, rounding once made it a hair higher than its room.
  let with_one: Vec<_> = (500..=640)
    .filter(|height| {
      screen.resize(1200, *height);
      thumbs(&screen.drawn()) > 0
    })
    .collect();
  assert_eq!(with_one, [0; 0], "1200 wide and as high as these");

  screen.key("Right");
  screen.settle();
  screen.resize(1920, 1040);
  let pixels = "picture-over-2-pixels";
  assert!(screen.bounds(pixels).width < 1856.0);
  assert_eq!(thumbs(&screen.drawn()), 0, "1920 x 1040");
  screen.click(pixels);
  assert_eq!(screen.bounds(pixels).width, 2560.0);
  assert_eq!(thumbs(&screen.drawn()), 2, "in its own size it has both");
}

#[test]
fn pictures_are_never_larger_than_they_are() {
  let _alone = alone();
  let mut screen = Message::of([there(120, 80)], 0).opened(SIZE);
  let middle = BELOW_THE_BAR + (900.0 - BELOW_THE_BAR - MARGIN) / 2.0;
  assert_stands(
    screen.bounds("picture-over-1-pixels"),
    (768.0 - 60.0, middle - 40.0, 120.0, 80.0),
  );
  screen.click("picture-over-1-pixels");
  assert!(is_open(&screen), "a press on it does nothing");
}

#[test]
fn pictures_come_and_go_at_once_and_only_the_dark_around_them_fades() {
  let _alone = alone();
  let whole = [(0.0, TITLE_BAR, 1.0), (TITLE_BAR, 900.0 - TITLE_BAR, 1.0)];
  for is_reduced in [false, true] {
    let mut screen = Message::of([there(1280, 800)], 0).window(SIZE);
    screen.hold_still();
    if is_reduced {
      screen.reduce_motion();
    }
    assert_eq!(screen.scrims(), []);
    screen.click("open");
    assert!(is_open(&screen));
    if !is_reduced {
      screen.after(Duration::ZERO);
      screen.after(LINE_GROWS / 2);
      screen.after(Duration::ZERO);
      let seen: Vec<_> = screen.scrims().into_iter().map(|(.., seen)| seen).collect();
      assert!(
        matches!(*seen, [bar, page] if bar == page && page > 0.0 && page < 1.0),
        "{seen:?}"
      );
      screen.after(LINE_GROWS / 2);
      screen.after(Duration::ZERO);
    }
    assert_eq!(screen.scrims(), whole);
    screen.key("Esc");
    assert!(!is_open(&screen));
    if !is_reduced {
      screen.after(Duration::ZERO);
      screen.after(GOES);
      screen.after(Duration::ZERO);
    }
    assert_eq!(screen.scrims(), []);
  }
}

#[test]
fn pictures_lead_to_the_others_and_stop_at_both_ends() {
  let _alone = alone();
  let message = Message::of([there(1280, 800), there(300, 200), there(960, 1280)], 1);
  let mut screen = message.opened((900, 600));
  let mut seen = vec![1];
  for (key, at) in [("Right", 2), ("Right", 2), ("Left", 1), ("Left", 0), ("Left", 0)] {
    screen.key(key);
    screen.settle();
    if seen.last() != Some(&at) {
      seen.push(at);
    }
    let number = at + 1;
    assert!(screen.shows(&format!("{number} of 3")), "{key} to {number}");
    assert_eq!(
      screen
        .ids("picture-over-")
        .iter()
        .filter(|id| id.ends_with("-pixels"))
        .count(),
      1
    );
    assert_eq!(
      screen.label(&format!("picture-over-{number}-pixels")),
      format!("Picture {number}")
    );
    assert_eq!(screen.label("picture-over"), format!("Picture {number}"));
  }
  for (id, at) in [
    ("picture-over-before", 0),
    ("picture-over-after", 1),
    ("picture-over-after", 2),
    ("picture-over-after", 2),
    ("picture-over-before", 1),
  ] {
    screen.click(id);
    screen.settle();
    if seen.last() != Some(&at) {
      seen.push(at);
    }
    assert!(screen.is_there(&format!("picture-over-{}-pixels", at + 1)), "{id}");
  }
  assert_eq!(message.shown.get_untracked(), seen);
}

#[test]
fn pictures_that_are_alone_have_only_the_cross() {
  let _alone = alone();
  let message = Message::of([there(1280, 800)], 0);
  let mut screen = message.opened(SIZE);
  assert!(!screen.is_there("picture-over-before") && !screen.is_there("picture-over-after"));
  assert_eq!(screen.text("picture-over"), screen.text("picture-over-close"));
  assert_eq!(bar(&mut screen).width, 36.0);
  for key in ["Left", "Right"] {
    screen.key(key);
  }
  assert!(screen.is_there("picture-over-1-pixels"));
  assert_eq!(message.shown.get_untracked(), [0]);
}

#[test]
fn pictures_in_their_own_size_are_scrolled_first() {
  let _alone = alone();
  for by_key in [false, true] {
    let message = Message::of([there(2400, 1200), there(2000, 1000)], 0);
    let mut screen = message.opened((900, 600));
    let pixels = "picture-over-1-pixels";
    let whole = screen.bounds(pixels);
    assert!(is_near(whole.width, 900.0 - 2.0 * MARGIN));
    if by_key {
      while screen.focus().as_deref() != Some(pixels) {
        screen.key("Tab");
      }
      screen.key("Enter");
    } else {
      screen.click(pixels);
    }
    screen.settle();
    let large = screen.bounds(pixels);
    assert_eq!((large.width, large.height), (2400.0, 1200.0));
    screen.key("Right");
    screen.settle();
    assert_eq!(screen.bounds(pixels).x, large.x - 40.0, "by key: {by_key}");
    screen.hold("Right", 60);
    screen.settle();
    let end = screen.bounds(pixels);
    assert_eq!(end.x + end.width, 900.0 - MARGIN, "one that is held only scrolls");
    screen.key("Right");
    screen.settle();
    assert!(screen.shows("2 of 2"));
    let next = screen.bounds("picture-over-2-pixels");
    assert!(is_near(next.width, 900.0 - 2.0 * MARGIN), "the next is whole");
    screen.key("Left");
    screen.settle();
    assert_eq!(screen.bounds(pixels), whole);
  }
}

#[test]
fn pictures_in_their_own_size_are_scrolled_with_the_wheel_held_down() {
  let _alone = alone();
  let message = Message::of([there(2400, 1200)], 0);
  let mut screen = message.opened((900, 600));
  let pixels = "picture-over-1-pixels";
  let whole = screen.bounds(pixels);
  screen.drag_wheel(pixels, (60.0, 60.0));
  assert_eq!(screen.bounds(pixels), whole, "there is nothing to scroll");
  screen.click(pixels);
  screen.settle();
  let large = screen.bounds(pixels);
  screen.press_wheel_at(450.0, 300.0);
  screen.pull(60.0, 0.0);
  let right = screen.bounds(pixels);
  assert!(right.x < large.x && right.y == large.y, "{right:?}");
  screen.pull(60.0, 40.0);
  let both = screen.bounds(pixels);
  assert!(both.x < right.x && both.y < right.y, "{both:?}");
  screen.key("Esc");
  assert!(!screen.is_pulled());
  screen.release_wheel();
  assert_eq!(screen.bounds(pixels), both);
  screen.click_at(10.0, 590.0, MouseButton::Middle, 1);
  screen.settle();
  assert!(is_open(&screen), "neither Esc nor the wheel has closed it");
  assert_eq!(message.page_heard.get_untracked(), [""; 0]);
}

#[test]
fn pictures_are_closed_and_the_focus_is_where_it_was() {
  let _alone = alone();
  let ways = [
    "Esc",
    "cross",
    "cross by key",
    "beside",
    "between",
    "beside the bar",
    "below",
  ];
  for (way, goes_on) in ways.into_iter().flat_map(|way| [(way, false), (way, true)]) {
    let message = Message::of([there(1280, 800), there(300, 200)], 0);
    let mut screen = message.opened(SIZE);
    assert_eq!(screen.focus().as_deref(), Some("picture-over"));
    if goes_on {
      screen.click("picture-over-after");
      screen.settle();
    }
    let bar = bar(&mut screen);
    let count = (bar.x + bar.width / 2.0 - 16.0, bar.y + bar.height / 2.0);
    for (x, y) in [count, (bar.x + 2.0, bar.y + 18.0), (768.0, 480.0)] {
      screen.click_at(x, y, MouseButton::Left, 1);
      assert!(is_open(&screen), "a press at {x}, {y} is none beside it");
    }
    let mut press = |x, y| screen.click_at(x, y, MouseButton::Left, 1);
    match way {
      "Esc" => screen.key("Esc"),
      "cross" => screen.click("picture-over-close"),
      "cross by key" => {
        while screen.focus().as_deref() != Some("picture-over-close") {
          screen.key("Tab");
        }
        screen.key("Enter");
      }
      "beside" => press(60.0, 480.0),
      "between" => press(768.0, BELOW_THE_BAR - 6.0),
      "beside the bar" => press(bar.x - 10.0, bar.y + 18.0),
      _ => press(768.0, 890.0),
    }
    assert!(!is_open(&screen), "{way}");
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("open"), "{way}, goes on: {goes_on}");
    assert_eq!(message.page_heard.get_untracked(), [""; 0], "{way}");
  }
}

#[test]
fn pictures_stay_open_when_the_second_press_of_a_double_click_falls_beside_them() {
  let _alone = alone();
  let mut screen = Message::of([there(300, 200)], 0).window(SIZE);
  let button = screen.bounds("open");
  let (x, y) = (button.x + button.width / 2.0, button.y + button.height / 2.0);
  screen.click_at(x, y, MouseButton::Left, 1);
  screen.wait(DOUBLE / 2);
  screen.click_at(x, y, MouseButton::Left, 1);
  screen.settle();
  assert!(is_open(&screen));
  screen.wait(DOUBLE);
  screen.click_at(x, y, MouseButton::Left, 1);
  assert!(!is_open(&screen));
}

#[test]
fn pictures_keep_the_focus_and_the_keys() {
  let _alone = alone();
  let message = Message::of([there(2400, 1200), there(300, 200)], 0);
  let mut screen = message.opened((900, 600));
  let mut through = |keys: usize| -> Vec<String> {
    let mut focus = || {
      screen.key("Tab");
      screen.focus().expect("it stays in it")
    };
    (0..keys).map(|_| focus()).collect()
  };
  let round = ["picture-over-after", "picture-over-close", "picture-over-1-pixels"];
  assert_eq!(through(6), [round, round].concat());

  while screen.focus().as_deref() != Some("picture-over-after") {
    screen.key("Tab");
  }
  screen.key("Enter");
  screen.settle();
  assert_eq!(
    screen.focus().as_deref(),
    Some("picture-over"),
    "the arrow that had it leads no further"
  );
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("picture-over-before"));
  screen.key("Left");
  screen.key("Shift+Tab");
  assert_eq!(screen.focus().as_deref(), Some("picture-over-1-pixels"));
  screen.key("Right");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("picture-over"), "that picture is gone");

  let first = screen.bounds("line-0");
  for key in ["Down", "PageDown", "End", "Space", "Enter", "Left", "Right"] {
    screen.key(key);
    screen.settle();
    assert!(is_open(&screen), "{key}");
  }
  screen.scroll("picture-over", 400.0);
  screen.settle();
  assert_eq!(screen.bounds("line-0"), first, "the page behind it does not scroll");
  screen.hold("Esc", 5);
  assert!(!is_open(&screen));
  assert_eq!(message.page_heard.get_untracked(), [""; 0]);
}

#[test]
fn pictures_leave_the_focus_and_the_keys_to_a_dialog_over_them() {
  let _alone = alone();
  let message = Message::of([there(1280, 800), there(300, 200)], 0);
  let mut screen = message.opened(SIZE);
  while screen.focus().as_deref() != Some("picture-over-1-pixels") {
    screen.key("Tab");
  }
  screen.dialogs.open_over(Asks::Closing);
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("stay"));
  for key in ["Right", "Left", "Right"] {
    screen.key(key);
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("stay"));
  }
  assert_eq!(message.shown.get_untracked(), [0]);
  screen.key("Esc");
  screen.settle();
  assert!(is_open(&screen) && !screen.is_there("stay"));
  assert_eq!(screen.focus().as_deref(), Some("picture-over-1-pixels"));
}

#[test]
fn pictures_stay_until_the_next_one_can_be_shown() {
  let _alone = alone();
  let message = Message::of([there(1280, 800), there(8000, 6000), Got::NotYet], 0);
  let mut screen = message.opened(SIZE);
  let (one, two, three) = (
    "picture-over-1-pixels",
    "picture-over-2-pixels",
    "picture-over-3-pixels",
  );
  let first = screen.bounds(one);
  screen.key("Right");
  assert!(screen.shows("2 of 3"));
  assert!(!screen.is_there(two), "it is being read");
  while !screen.is_there(two) {
    assert_eq!(screen.bounds(one), first);
    screen.turn();
  }
  assert!(!screen.is_there(one));
  let at_first = screen.bounds(two);
  screen.settle();
  assert_eq!(
    screen.bounds(two),
    at_first,
    "it is as large as it stays from the start"
  );

  screen.key("Right");
  screen.settle();
  assert!(screen.shows("3 of 3") && screen.is_there(two) && !screen.is_there(three));
  screen.wait(LONGER_THAN_A_MOMENT);
  assert!(!screen.is_there(two));
  assert!(
    screen.outline().contains("picture-over-3"),
    "it says that it is on its way"
  );
  assert!(is_open(&screen));
  message.change(2, |picture| picture.got = there(300, 200));
  screen.settle();
  assert_eq!(screen.bounds(three).width, 300.0);
}

#[test]
fn pictures_come_while_it_is_open() {
  let _alone = alone();
  let message = Message::of([Got::NotYet], 0);
  let mut screen = message.opened(SIZE);
  assert!(
    is_open(&screen) && !screen.is_there("picture-over-1"),
    "at first there is nothing"
  );
  screen.wait(LONGER_THAN_A_MOMENT);
  let waits = screen.bounds("picture-over-1");
  assert!(waits.width > 0.0);
  message.change(0, |picture| picture.got = there(300, 200));
  screen.settle();
  assert_eq!(screen.bounds("picture-over-1-pixels").width, 300.0);

  let one = message.pictures.get_untracked()[0].clone();
  message.pictures.set([one.clone(), one].into());
  screen.settle();
  assert!(screen.shows("1 of 2"));
  screen.key("Right");
  assert!(screen.shows("2 of 2") && screen.is_there("picture-over-2-pixels"));
}

#[test]
fn pictures_do_not_move_what_leads_to_the_others() {
  let _alone = alone();
  let same = there(300, 200);
  let message = Message::of((0..12).map(|_| same.clone()), 0);
  let mut screen = message.opened(SIZE);
  let first = bar(&mut screen);
  for _ in 0..11 {
    screen.key("Right");
    assert_eq!(bar(&mut screen), first);
  }
  assert!(screen.shows("12 of 12"));
}

#[test]
fn pictures_that_cannot_be_shown_have_their_place() {
  let _alone = alone();
  let broken = Got::There(image(b"no picture"));
  let message = Message::of([Got::Never, broken], 0);
  let long = format!("1 of 2 · invoice\u{202e}{}", "gpj.exe ".repeat(30));
  message.change(0, |picture| picture.label = long.clone());
  let mut screen = message.opened((720, 480));
  for number in [1, 2] {
    assert!(screen.shows("This picture can’t be shown"), "{number}");
    assert!(screen.shows(&format!("{number} of 2")));
    assert_eq!(screen.sticks_out_of("picture-over"), [""; 0]);
    screen.key("Right");
    screen.settle();
  }
  screen.key("Left");
  let label = screen.label("picture-over");
  assert!(label.len() > 240 && !label.contains('\u{202e}'), "{label}");
  screen.click_at(360.0, 260.0, MouseButton::Left, 1);
  assert!(is_open(&screen), "what is said is not beside it");
}

#[test]
fn pictures_draw_nothing_but_themselves() {
  let _alone = alone();
  let mut screen = Message::of([there(1280, 800), there(300, 200)], 0).opened(SIZE);
  let renders = screen.renders(|screen| screen.key("Right"));
  for component in ["Window", "OverThePage", "Host", "Dimmed"] {
    assert!(!renders.contains_key(component), "{renders:?}");
  }
}
