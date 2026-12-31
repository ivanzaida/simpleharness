use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::MouseButton;
use lurq::components::{Column, Row};
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_ui::controls::{input, main, plain, quiet};
use simpleharness_ui::dialog::{buttons, dialog, says};
use simpleharness_ui::dialogs::{Dialogs, Opened, Own};
use simpleharness_ui::keys::{self, Listening};
use simpleharness_ui::menu::{Handle, item, menu};
use simpleharness_ui::motion::{LINE_GROWS, grows};

use crate::keys::Models;
use crate::support::Screen;

struct Asks {
  dialogs: Dialogs<Own>,
  heard: Signal<u32>,
  _keys: [Listening; 2],
}

impl Component for Asks {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let heard = ctx.signal(0);
    let keys = ["Esc", "Enter"].map(|key| {
      let heard = heard.clone();
      keys::on_page(ctx, key, move || {
        heard.update(|times| *times += 1);
        true
      })
    });
    Self {
      dialogs: Dialogs::of(ctx),
      heard,
      _keys: keys,
    }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    let dialogs = self.dialogs.clone();
    Column::new()
      .child(plain(&format!("Heard {}", self.heard.get())))
      .child(quiet("Before").id("before"))
      .child(quiet("Delete").id("delete").on_click(move |_| dialogs.open(QUESTION)))
  }
}

const QUESTION: Own = Own {
  name: "question",
  draws: |ctx, opened| ctx.mount_keyed::<Question>(&opened.number().to_string(), opened),
};

const ON_TOP: Own = Own {
  name: "on top",
  draws: |ctx, opened| ctx.mount_keyed::<OnTop>(&opened.number().to_string(), opened),
};

struct Question {
  text: Signal<String>,
  tag: Signal<String>,
  tags: Signal<Vec<String>>,
  more: Handle,
}

impl Component for Question {
  type Props = Opened<Own>;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      text: Signal::new(String::new()),
      tag: Signal::new(String::new()),
      tags: ctx.signal(Vec::new()),
      more: Handle::new(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<Opened<Own>>().clone();
    let dialogs = Dialogs::<Own>::of(ctx);
    let close = {
      let opened = opened.clone();
      move || dialogs.close(&opened)
    };
    let more = self.more.on(quiet("More")).id("more").mount(ctx);
    opened.on_enter(close.clone());
    dialog(ctx, &opened, "Delete this chat?")
      .child(says(
        "What was said in it is gone. What was changed in the project stays.",
      ))
      .child(input("Name", &self.text).id("name"))
      .child(input("Tag", &self.tag).id("tag").on_submit({
        let tags = self.tags.clone();
        move |tag| tags.update(|tags| tags.push(tag.to_owned()))
      }))
      .child(says(&format!("Tags: {}", self.tags.get().join(", "))))
      .child(more)
      .child(menu(&self.more).item(item("Rename").id("rename")))
      .child(ctx.mount::<Models>(()))
      .footer(buttons([
        quiet("Cancel").id("cancel").on_click({
          let close = close.clone();
          move |_| close()
        }),
        main("Delete").id("confirm").on_click(move |_| close()),
      ]))
  }
}

struct OnTop;

impl Component for OnTop {
  type Props = Opened<Own>;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<Opened<Own>>().clone();
    let dialogs = Dialogs::<Own>::of(ctx);
    opened.on_enter({
      let opened = opened.clone();
      move || dialogs.close(&opened)
    });
    dialog(ctx, &opened, "On top").child(says("Over the other one."))
  }
}

fn opened() -> Screen {
  let mut screen = Screen::of((900, 600), |ctx| ctx.mount::<Asks>(()));
  screen.click("delete");
  assert!(screen.is_there("confirm"));
  assert!(screen.shows("Delete this chat?"));
  screen
}

struct Long;

impl Component for Long {
  type Props = Opened<Own>;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<Opened<Own>>().clone();
    let lines = (0..100).map(|line| {
      Row::new()
        .id(format!("line-{line}"))
        .child(says(&format!("Line {line}")))
    });
    let lines = lines.map(Element::from);
    dialog(ctx, &opened, "Add server").id("long").children(lines)
  }
}

fn long() -> Screen {
  const LONG: Own = Own {
    name: "long",
    draws: |ctx, opened| ctx.mount_keyed::<Long>(&opened.number().to_string(), opened),
  };
  let mut screen = Screen::of((1536, 900), |ctx| {
    let dialogs = Dialogs::<Own>::of(ctx);
    quiet("Open").id("open").on_click(move |_| dialogs.open(LONG)).into()
  });
  screen.click("open");
  screen
}

#[test]
fn dialogs_are_as_high_as_the_window_has_room() {
  let mut screen = long();
  for (window, y, height) in [
    ((1536, 900), 100.0, 700.0),
    ((2560, 1440), 100.0, 1240.0),
    ((1536, 880), 90.0, 700.0),
    ((900, 600), 32.0, 536.0),
  ] {
    screen.resize(window.0, window.1);
    screen.settle();
    let bounds = screen.bounds("long");
    assert_eq!((bounds.y, bounds.height), (y, height), "{window:?}");
  }
}

const LINE: f32 = 20.0;
const ROW: f32 = 60.0;

struct Grows(Signal<f32>);

impl Component for Grows {
  type Props = Opened<Own>;

  fn create(ctx: &mut Ctx) -> Self {
    Self(ctx.signal(200.0))
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<Opened<Own>>().clone();
    let by = |more: f32| {
      let high = self.0.clone();
      move |_| high.update(|high| *high += more)
    };
    dialog(ctx, &opened, "Add server")
      .id("grows")
      .child(grows(
        "grown",
        Column::new().id("body").height(self.0.get()).child(says("First")),
      ))
      .footer(buttons([
        quiet("Line").id("line").on_click(by(LINE)),
        quiet("Less").id("less").on_click(by(-ROW)),
        main("More").id("more").on_click(by(ROW)),
      ]))
  }
}

fn just_fits() -> Screen {
  const GROWS: Own = Own {
    name: "grows",
    draws: |ctx, opened| ctx.mount_keyed::<Grows>(&opened.number().to_string(), opened),
  };
  let mut screen = Screen::of((1536, 900), |ctx| {
    let dialogs = Dialogs::<Own>::of(ctx);
    quiet("Open").id("open").on_click(move |_| dialogs.open(GROWS)).into()
  });
  screen.click("open");
  while screen.bounds("grows").height + LINE <= 700.0 {
    screen.click("line");
    screen.settle();
  }
  screen.hold_still();
  screen
}

fn above_the_first(screen: &mut Screen) -> f32 {
  screen.bounds("body").y - screen.bounds("grows").y
}

#[test]
fn dialogs_that_begin_to_scroll_or_end_it_move_nothing_at_once() {
  const STEP: Duration = Duration::from_millis(4);
  let mut screen = just_fits();
  let fits = above_the_first(&mut screen);
  let scrolls = fits + 17.0;
  for (press, to) in [("more", scrolls), ("less", fits), ("less", fits)] {
    let from = above_the_first(&mut screen);
    screen.click(press);
    screen.after(Duration::ZERO);
    let (mut before, mut passed) = (from, Duration::ZERO);
    let mut is_between = false;
    while passed < LINE_GROWS {
      let now = above_the_first(&mut screen);
      assert!((now - before).abs() <= 6.0, "{now} after {before}");
      assert!((now - to).abs() <= (before - to).abs(), "{now} after {before}");
      is_between |= now > fits && now < scrolls;
      before = now;
      screen.after(STEP);
      passed += STEP;
    }
    assert_eq!(is_between, from != to, "{press}");
    screen.after(Duration::ZERO);
    assert_eq!(above_the_first(&mut screen), to, "{press}");
    screen.draws_in(Duration::from_secs(1));
    assert_eq!(above_the_first(&mut screen), to, "{press}");
    assert_eq!(screen.draws_in(Duration::from_secs(1)), 0, "it draws on");
  }
}

#[test]
fn dialogs_that_begin_to_scroll_turn_round_from_where_they_are() {
  let mut screen = just_fits();
  let fits = above_the_first(&mut screen);
  screen.click("more");
  screen.after(Duration::ZERO);
  let mut before = fits;
  while before == fits {
    screen.after(Duration::from_millis(4));
    before = above_the_first(&mut screen);
  }
  assert!(before < fits + 17.0, "{before}");
  screen.click("less");
  screen.after(Duration::ZERO);
  let turned = above_the_first(&mut screen);
  assert!((turned - before).abs() <= 1.0, "{turned} after {before}");
  screen.rest();
  assert_eq!(above_the_first(&mut screen), fits);
}

#[test]
fn dialogs_scroll_at_once_with_less_motion_or_another_window_or_as_they_come() {
  let mut screen = just_fits();
  let scrolls = above_the_first(&mut screen) + 17.0;
  screen.resize(1536, 700);
  screen.after(Duration::ZERO);
  assert_eq!(above_the_first(&mut screen), scrolls);

  let mut screen = just_fits();
  screen.reduce_motion();
  screen.click("more");
  screen.settle();
  assert_eq!(above_the_first(&mut screen), scrolls);

  let mut screen = long();
  screen.key("Esc");
  screen.hold_still();
  screen.click("open");
  screen.after(Duration::ZERO);
  let begins = screen.bounds("line-0").y;
  screen.rest();
  assert_eq!(screen.bounds("line-0").y, begins);
}

#[test]
fn dialogs_scroll_with_the_wheel_held_down_and_stay_open() {
  let mut screen = long();
  let (stood, focused) = (screen.bounds("line-0").y, screen.focus());
  let is_at = |screen: &mut Screen| stood - screen.bounds("line-0").y;
  screen.drag_wheel("line-10", (0.0, 100.0));
  assert!(!screen.is_pulled() && is_at(&mut screen) > 50.0);
  screen.drag_wheel("line-20", (0.0, -200.0));
  assert_eq!(is_at(&mut screen), 0.0);
  screen.press_wheel("line-10");
  screen.pull(0.0, 60.0);
  assert!(screen.is_pulled());
  screen.key("Esc");
  assert!(!screen.is_pulled() && screen.dialogs.is_open());
  screen.release_wheel();
  assert_eq!(screen.focus(), focused);
}

#[test]
fn dialogs_give_the_focus_back() {
  for closes in ["Esc", "cancel"] {
    let mut screen = opened();
    screen.click("name");
    assert_eq!(screen.focus().as_deref(), Some("name"));
    match closes {
      "Esc" => screen.key("Esc"),
      button => screen.click(button),
    }
    assert!(!screen.is_there("confirm"), "after {closes}");
    assert!(!screen.dialogs.is_open());
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("delete"), "after {closes}");
  }
}

#[test]
fn dialogs_keep_the_focus_inside() {
  let mut screen = opened();
  for _ in 0..12 {
    screen.key("Tab");
    let focus = screen.focus();
    assert!(
      !matches!(focus.as_deref(), Some("before" | "delete")),
      "the focus is behind the dialog"
    );
  }
}

#[test]
fn dialogs_cover_what_is_behind_them() {
  let mut screen = opened();
  let number = screen.dialogs.all().get_untracked()[0].number();
  screen.click("before");
  screen.click("delete");
  let open = screen.dialogs.all().get_untracked();
  assert_eq!(open.len(), 1);
  assert_eq!(
    open[0].number(),
    number,
    "a press beside it neither closes it nor reaches what is behind"
  );
}

#[test]
fn dialogs_stay_when_a_menu_in_them_is_closed() {
  let mut screen = opened();
  screen.click("more");
  assert!(screen.is_there("rename"));
  screen.key("Esc");
  assert!(!screen.is_there("rename"));
  assert!(screen.is_there("confirm"), "Esc closes the topmost thing alone");
  screen.key("Esc");
  assert!(!screen.is_there("confirm"));
}

#[test]
fn dialogs_come_back_as_they_were() {
  let mut screen = opened();
  screen.click("name");
  screen.write("Winter");
  screen.dialogs.open_over(ON_TOP);
  screen.turn();
  assert!(screen.shows("On top"));
  assert_eq!(screen.dialogs.all().get_untracked().len(), 2);
  screen.key("Esc");
  assert_eq!(screen.dialogs.all().get_untracked().len(), 1);
  assert_eq!(screen.value("name"), "Winter");
}

#[test]
fn dialogs_keep_what_was_typed_while_the_page_changes() {
  let (comes, goes) = (Signal::new(false), Signal::new(true));
  let (is_new, is_there) = (comes.clone(), goes.clone());
  let mut screen = Screen::of((900, 600), move |ctx| {
    let new = is_new.get().then(|| ctx.mount::<OnThePage>("new"));
    let old = is_there.get().then(|| ctx.mount::<OnThePage>("old"));
    Column::new().with_children(new).with_children(old).into()
  });
  screen.dialogs.open(QUESTION);
  screen.settle();
  screen.click("name");
  screen.write("Winter");
  comes.set(true);
  screen.turn();
  assert!(screen.shows("new") && screen.shows("old"));
  assert_eq!(screen.value("name"), "Winter", "something has come");
  comes.set(false);
  goes.set(false);
  screen.turn();
  assert!(!screen.shows("new") && !screen.shows("old"));
  assert_eq!(screen.value("name"), "Winter", "all has gone");
  assert_eq!(screen.focus().as_deref(), Some("name"));
}

struct OnThePage;

impl Component for OnThePage {
  type Props = &'static str;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    plain(ctx.props::<&'static str>())
  }
}

#[test]
fn dialogs_do_their_main_thing_when_they_are_on_top() {
  let mut screen = opened();
  let open = |screen: &Screen| screen.dialogs.all().get_untracked().len();
  screen.dialogs.open_over(ON_TOP);
  screen.settle();
  assert_eq!(open(&screen), 2);
  screen.hold("Enter", 4);
  assert_eq!(open(&screen), 1, "held, it was meant for the one on top alone");

  screen.click("more");
  screen.key("Enter");
  assert!(!screen.is_there("rename"));
  screen.click("models");
  screen.click("find");
  screen.key("Enter");
  assert!(!screen.is_there("fable"));
  assert_eq!(open(&screen), 1, "in a menu it chooses");

  screen.click("tag");
  screen.write("winter");
  screen.hold("Enter", 4);
  assert_eq!(
    open(&screen),
    1,
    "in a field that does something with it, that is all it does"
  );
  assert!(screen.shows("Tags: winter") && !screen.shows("winter, winter"));

  while screen.focus().as_deref() != Some("models") {
    screen.key("Tab");
  }
  screen.key("Enter");
  assert!(screen.is_there("fable"));
  screen.key("Esc");
  assert_eq!(open(&screen), 1);
  screen.click("name");
  screen.key("Enter");
  assert_eq!(open(&screen), 0);
}

#[test]
fn dialogs_close_one_at_a_time() {
  let mut screen = opened();
  screen.dialogs.open_over(ON_TOP);
  screen.settle();
  for left in [1, 0] {
    screen.hold("Esc", 5);
    assert_eq!(screen.dialogs.all().get_untracked().len(), left);
  }
}

#[test]
fn dialogs_are_still_drawn_until_the_frame_after_they_were_closed() {
  let mut screen = opened();
  let dialogs = screen.dialogs.clone();
  screen.before_the_next_frame(|_| {
    dialogs.close_all();
    assert!(!dialogs.has(&QUESTION) && dialogs.has_or_still_draws(&QUESTION));
    assert!(!dialogs.has_or_still_draws(&ON_TOP));
  });
  assert!(!dialogs.has_or_still_draws(&QUESTION));
}

#[test]
fn dialogs_keep_a_held_key_from_the_page() {
  for key in ["Esc", "Enter"] {
    let mut screen = opened();
    screen.hold(key, 5);
    assert!(!screen.dialogs.is_open(), "{key} has closed it");
    assert!(
      screen.shows("Heard 0"),
      "{key} was meant for the dialog, however long it is held"
    );
    // Beside the button that has the focus again.
    screen.click_at(500.0, 500.0, MouseButton::Left, 1);
    screen.key(key);
    assert!(screen.shows("Heard 1"), "{key}");
  }
}
