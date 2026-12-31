mod dialogs;
mod frames;
mod low;
mod motion;
mod presses;
mod rows;
mod sight;
mod tips;

use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::app::events::{MouseButton, MouseEvent};
use lurq::components::{Column, Row};
use lurq::core::{ElementRef, Memo, Signal};
use lurq::node::Element;
use lurq::ui::{MenuItem, MenuKeys};
use simpleharness_ui::controls::{menu_button, quiet};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::keys::{self, Listening};
use simpleharness_ui::menu::{ByKey, Handle, Line, Menu, OnPage, WIDE, WIDTH, choice, item, menu, more, note, search};
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::rows::badge;

use self::sight::Sight;
use crate::support::Screen;

const SIZE: (u32, u32) = (700, 600);
/// How long the pointer rests before something is said about what lies under it.
const REST: Duration = Duration::from_secs(1);
const LONG: &str = "Northwind client of the harbour office, with the timetables of all the winters before";
const RIGHT_TO_LEFT: &str = "جداول العبارات الشتوية لميناء الشمال كما كتبها مكتب الميناء في السنة الماضية";

#[derive(Clone, Default)]
struct Heard(Arc<Mutex<Vec<String>>>);

impl Heard {
  fn hears(&self, what: &str) -> impl Fn() + Clone + Send + Sync + 'static {
    let (own, what) = (self.0.clone(), what.to_owned());
    move || own.lock().unwrap().push(what.clone())
  }

  fn take(&self) -> Vec<String> {
    std::mem::take(&mut self.0.lock().unwrap())
  }
}

type Fills = Arc<dyn Fn(&mut Ctx, Menu) -> Menu + Send + Sync>;

#[derive(Clone)]
struct Place {
  left: f32,
  top: f32,
  fills: Fills,
  behind: Heard,
}

impl PartialEq for Place {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.fills, &other.fills)
  }
}

struct Opens {
  handle: Handle,
}

impl Component for Opens {
  type Props = Place;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      handle: Handle::new(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Place {
      left,
      top,
      fills,
      behind,
    } = ctx.props::<Place>().clone();
    let pressed = behind.hears("behind");
    let handle = self.handle.clone();
    let menu = fills(ctx, menu(&self.handle).id("menu"));
    let buttons = Row::new()
      .child(self.handle.on(menu_button("Opens")).id("opens").mount(ctx))
      .child(quiet("Behind").id("behind").on_click(move |_| pressed()));
    Column::new()
      .size(SIZE.0 as f32, SIZE.1 as f32)
      .padding_start(left)
      .padding_top(top)
      .on_mouse_click(MouseButton::Right, move |event: MouseEvent| {
        handle.open_at((event.x, event.y));
      })
      .child(buttons)
      .child(menu)
  }
}

fn opens_at(
  (left, top): (f32, f32),
  size: (u32, u32),
  fills: impl Fn(&mut Ctx, Menu) -> Menu + Send + Sync + 'static,
) -> (Screen, Heard) {
  let behind = Heard::default();
  let place = Place {
    left,
    top,
    fills: Arc::new(fills),
    behind: behind.clone(),
  };
  let screen = Screen::of(size, move |ctx| ctx.mount::<Opens>(place.clone()));
  (screen, behind)
}

fn opened(fills: impl Fn(&mut Ctx, Menu) -> Menu + Send + Sync + 'static) -> Screen {
  let (mut screen, _) = opens_at((40.0, 40.0), SIZE, fills);
  screen.click("opens");
  screen.settle();
  screen
}

fn bottom(screen: &mut Screen, id: &str) -> f32 {
  let bounds = screen.bounds(id);
  bounds.y + bounds.height
}

fn right(screen: &mut Screen, id: &str) -> f32 {
  let bounds = screen.bounds(id);
  bounds.x + bounds.width
}

fn lines(many: usize) -> impl Iterator<Item = MenuItem> {
  (0..many).map(|number| item(&format!("Line {number}")).id(format!("line-{number}")))
}

#[test]
fn menus_open_at_their_button_where_there_is_room() {
  for (left, top) in [(40.0, 100.0), (40.0, 520.0), (560.0, 100.0), (560.0, 520.0)] {
    let (mut screen, _) = opens_at((left, top), SIZE, |_, menu| menu.items(lines(4)));
    screen.click("opens");
    screen.settle();
    let (menu, button) = (screen.bounds("menu"), screen.bounds("opens"));
    if top < 300.0 {
      assert_eq!(menu.y, button.y + button.height + 4.0);
    } else {
      assert_eq!(menu.y + menu.height, button.y - 4.0);
    }
    if left < 300.0 {
      assert_eq!(menu.x, button.x);
    } else {
      assert_eq!(menu.x + menu.width, SIZE.0 as f32);
    }
  }
}

#[test]
fn menus_stand_beside_their_button_as_far_as_they_are_told() {
  let (beyond, away) = (8.0, 20.0);
  for (placement, at) in [
    (Placement::TopStart, (200.0, 400.0)),
    (Placement::TopEnd, (400.0, 400.0)),
    (Placement::BottomStart, (200.0, 100.0)),
    (Placement::BottomEnd, (400.0, 100.0)),
    // Neither has the room it asks for, and is as far away on the other side.
    (Placement::TopStart, (200.0, 100.0)),
    (Placement::BottomEnd, (400.0, 500.0)),
  ] {
    let (mut screen, _) = opens_at(at, SIZE, move |_, menu| {
      menu.placement(placement).offset(beyond, away).items(lines(4))
    });
    screen.click("opens");
    screen.settle();
    let (menu, button) = (screen.bounds("menu"), screen.bounds("opens"));
    match placement {
      Placement::TopEnd | Placement::BottomEnd => {
        assert_eq!(menu.x + menu.width, button.x + button.width + beyond, "{placement:?}")
      }
      _ => assert_eq!(menu.x, button.x - beyond, "{placement:?}"),
    }
    match button.y > 300.0 {
      true => assert_eq!(menu.y + menu.height, button.y - away, "{placement:?}"),
      false => assert_eq!(menu.y, button.y + button.height + away, "{placement:?}"),
    }
  }
  let (mut screen, _) = opens_at((200.0, 400.0), SIZE, move |_, menu| {
    menu
      .placement(Placement::TopStart)
      .offset(beyond, away)
      .items(lines(40))
  });
  screen.click("opens");
  screen.settle();
  let (menu, button) = (screen.bounds("menu"), screen.bounds("opens"));
  assert_eq!((menu.y, menu.y + menu.height), (8.0, button.y - away), "a long one");
}

#[test]
fn menus_open_at_a_point_and_stay_in_the_window() {
  let (mut screen, _) = opens_at((40.0, 40.0), SIZE, |_, menu| menu.items(lines(4)));
  screen.click_at(300.0, 200.0, MouseButton::Right, 1);
  screen.settle();
  let menu = screen.bounds("menu");
  assert_eq!((menu.x, menu.y), (300.0, 200.0));
  screen.key("Esc");
  screen.click_at(690.0, 590.0, MouseButton::Right, 1);
  screen.settle();
  let menu = screen.bounds("menu");
  assert!(
    menu.x + menu.width <= 700.0 && menu.y + menu.height <= 600.0,
    "{menu:?}"
  );
}

#[test]
fn menus_are_drawn_line_by_line() {
  let mut screen = opened(|_, menu| {
    menu
      .heading("Of a chat")
      .item(item("Rename").id("rename").icon("pencil").detail("now"))
      .item(item("Archive").id("archive"))
      .separator()
      .item(item("Delete").id("delete"))
  });
  let (menu, rename, archive, delete) = (
    screen.bounds("menu"),
    screen.bounds("rename"),
    screen.bounds("archive"),
    screen.bounds("delete"),
  );
  assert_eq!(
    (menu.width, menu.height),
    (WIDTH, 4.0 + 28.0 * 4.0 + 9.0 + 4.0 * 2.0 + 4.0)
  );
  assert_eq!(
    (rename.x, rename.width, rename.height),
    (menu.x + 4.0, WIDTH - 8.0, 28.0)
  );
  assert_eq!(rename.y, menu.y + 4.0 + 28.0 + 2.0);
  assert_eq!(archive.y, rename.y + 28.0 + 2.0);
  assert_eq!(delete.y, archive.y + 28.0 + 2.0 + 9.0 + 2.0);
  assert_eq!(screen.bounds("archive-label").x, menu.x + 12.0);
  assert_eq!(screen.bounds("rename-label").x, menu.x + 12.0 + 16.0 + 8.0);
  assert_eq!(right(&mut screen, "rename-detail"), menu.x + WIDTH - 12.0);
}

fn accounts(menu: Menu, name: &str) -> Menu {
  menu
    .item(
      item(name)
        .id("account")
        .quiet()
        .detail("back tomorrow at 09:00")
        .checked(true),
    )
    .separator()
    .item(item("Manage accounts").opens())
}

#[test]
fn menus_grow_for_a_long_name_and_cut_it_but_never_a_time() {
  let width = |name: &'static str| {
    let mut screen = opened(move |_, menu| accounts(menu.width(240.0).grows(), name));
    assert_eq!(screen.sticks_out_of("menu"), [""; 0]);
    let time = screen.bounds("account-detail").width;
    (screen.bounds("menu").width, time)
  };
  let (short, whole) = width("Work");
  assert!((240.0..WIDE).contains(&short), "{short}");
  for name in [LONG, RIGHT_TO_LEFT] {
    assert_eq!(width(name), (WIDE, whole));
  }
  let mut screen = opened(|_, menu| accounts(menu, LONG));
  assert_eq!(
    screen.bounds("menu").width,
    WIDTH,
    "one that does not grow is as wide as it is drawn"
  );
  assert_eq!(screen.bounds("account-detail").width, whole);
  // The keys show it as well, and they begin on it.
  screen.key("Down");
  screen.settle();
  assert_eq!(screen.texts().matches(LONG).count(), 1);
  screen.hover("account");
  screen.wait(REST);
  assert_eq!(screen.texts().matches(LONG).count(), 2, "it is whole under the pointer");
}

#[test]
fn menus_cut_the_name_of_an_account_and_leave_that_of_the_model() {
  const MODEL: &str = "Opus 5.6";
  let model = |account: &'static str| {
    let mut screen = opened(move |_, menu| {
      let model = item(MODEL).id("model").icon("globe").beside("High");
      menu.width(300.0).item(model.named(account).checked(true))
    });
    assert_eq!(screen.sticks_out_of("menu"), [""; 0], "{account}");
    screen
  };
  let label = |screen: &mut Screen| screen.bounds("model-label").width;
  let whole = label(&mut model("Work"));
  for account in ["Northwind client of the harbour office", LONG, RIGHT_TO_LEFT] {
    let mut screen = model(account);
    assert_eq!(label(&mut screen), whole, "{account}");
    let detail = screen.bounds("model-detail").width;
    assert_eq!(
      detail,
      300.0 - 8.0 - 16.0 - (16.0 + 8.0 + whole) - 8.0 - (8.0 + 14.0),
      "{account}"
    );
    screen.hover("model-detail");
    screen.wait(REST);
    assert_eq!(screen.texts().matches(account).count(), 2, "{account}");
  }

  let both = |wide: bool| {
    opened(move |_, menu| {
      let line = item(LONG).id("line").named(RIGHT_TO_LEFT).checked(true);
      menu.width(if wide { 300.0 } else { 120.0 }).item(line)
    })
  };
  let mut screen = both(true);
  assert_eq!(screen.sticks_out_of("menu"), [""; 0]);
  assert_eq!(screen.bounds("line-detail").width, 80.0);
  assert_eq!(
    screen.bounds("line-label").width,
    300.0 - 8.0 - 16.0 - 8.0 - 80.0 - (8.0 + 14.0)
  );
  assert_eq!(both(false).sticks_out_of("menu"), [""; 0]);
}

#[test]
fn menus_say_why_a_choice_cannot_be_used_now() {
  let heard = Heard::default();
  let mut screen = opened({
    let heard = heard.clone();
    move |_, menu| {
      menu
        .item(item("Rename").id("rename").on_select(heard.hears("rename")))
        .item(
          item("Archive")
            .id("archive")
            .unavailable("still working")
            .on_select(heard.hears("archive")),
        )
        .item(item("Delete").id("delete").on_select(heard.hears("delete")))
    }
  });
  assert_eq!(screen.text("archive"), "Archive still working");
  assert_eq!(
    right(&mut screen, "archive-detail"),
    right(&mut screen, "archive") - 8.0
  );
  screen.click("archive");
  assert!(screen.is_there("menu"));
  assert_eq!(heard.take(), [""; 0]);
  screen.key("Down");
  screen.key("Enter");
  assert_eq!(heard.take(), ["delete"]);
}

#[test]
fn menus_choose_a_line_by_its_letter() {
  let heard = Heard::default();
  let line = {
    let heard = heard.clone();
    move |id: &'static str, key, can_be, keeps_open| ByKey {
      item: item(id).id(id),
      key,
      can_be,
      keeps_open,
      does: Arc::new(heard.hears(id)),
    }
  };
  let mut screen = opened(move |_, menu| {
    let away = line("Archive", "A", false, true);
    let away = ByKey {
      item: away.item.unavailable("still working"),
      ..away
    };
    menu
      .width(200.0)
      .by_key(line("Rename", "R", true, false))
      .by_key(away)
      .by_key(line("Pin", "P", true, true))
      .item(item("Delete").id("Delete"))
  });
  assert_eq!(screen.text("menu"), "Rename R Archive still working Pin P Delete");
  assert_eq!(screen.sticks_out_of("menu"), [""; 0]);

  for key in ["A", "Ctrl+R", "Shift+R", "Alt+R"] {
    screen.key(key);
    screen.settle();
    assert_eq!(heard.take(), [""; 0], "{key}");
    assert!(screen.is_there("menu"), "{key}");
  }
  // Letters that come one soon after the other are the beginning of one name.
  screen.wait(REST * 2);
  screen.key("D");
  assert_eq!(
    screen.focus().as_deref(),
    Some("Delete"),
    "others are found by their name"
  );
  screen.key("P");
  screen.settle();
  assert_eq!(heard.take(), ["Pin"]);
  assert!(screen.is_there("menu"));
  screen.hold("P", 3);
  assert_eq!(heard.take(), ["Pin"], "one that is held is pressed once");

  screen.key("R");
  screen.settle();
  assert_eq!(heard.take(), ["Rename"]);
  assert!(!screen.is_there("menu"));
  screen.key("R");
  assert_eq!(heard.take(), [""; 0], "it is heard only while the menu is open");
}

#[test]
fn menus_let_a_choice_say_what_it_means() {
  const SHORT: &str = "Edits there too. Asks before anything else.";
  const TWO_LINES: &str = "Asks only before it uses a secret, even outside the workspace. Commands aren’t sandboxed.";
  let mut screen = opened(|_, menu| {
    menu
      .width(372.0)
      .item(choice("pencil", "Workspace write", SHORT).id("write").checked(true))
      .item(choice("chevrons-right", "Autopilot", TWO_LINES).id("autopilot"))
  });
  let (write, autopilot) = (screen.bounds("write"), screen.bounds("autopilot"));
  assert!((54.0..58.0).contains(&write.height), "{write:?}");
  assert!((72.0..76.0).contains(&autopilot.height), "{autopilot:?}");
  assert_eq!(screen.bounds("write-label").x, write.x + 8.0 + 16.0 + 8.0);
  assert!(screen.is_there("write-leading"));
  assert_eq!(screen.said("write", "a11y_checked").as_deref(), Some("true"));
  assert!(screen.text("write-label").starts_with("Workspace write"));
  assert!(screen.text("write-label").ends_with(SHORT));
  assert_eq!(screen.sticks_out_of("menu"), [""; 0]);
}

fn long(menu: Menu, heard: &Heard) -> Menu {
  menu
    .heading("Projects")
    .child(note(LONG))
    .separator()
    .lines(lines(100).map({
      let heard = heard.clone();
      move |line| line.on_select(heard.hears("line"))
    }))
    .separator()
    .item(item("Add project").id("add"))
}

#[test]
fn menus_scroll_only_their_lines() {
  for (top, size) in [(40.0, SIZE), (300.0, SIZE), (520.0, SIZE), (100.0, (700, 400))] {
    let heard = Heard::default();
    let (mut screen, _) = opens_at((40.0, top), size, move |_, menu| long(menu, &heard));
    screen.click("opens");
    screen.settle();
    let within = |screen: &mut Screen, height: f32| {
      let (menu, button) = (screen.bounds("menu"), screen.bounds("opens"));
      assert!(
        menu.y >= 8.0 && menu.y + menu.height <= height - 8.0,
        "{menu:?} of {height}"
      );
      assert!(
        menu.y >= button.y + button.height || menu.y + menu.height <= button.y,
        "{menu:?}"
      );
      let room = (button.y - 12.0).max(height - button.y - button.height - 12.0);
      assert!(menu.height > room - 1.0, "{menu:?} takes the {room} there are");
    };
    within(&mut screen, size.1 as f32);
    assert!(screen.in_view("line-0") && screen.in_view("add") && !screen.in_view("line-99"));
    let add = screen.bounds("add");
    screen.scroll("line-0", 100_000.0);
    screen.settle();
    assert!(!screen.in_view("line-0") && screen.in_view("line-99"));
    assert_eq!(screen.bounds("add"), add);
    screen.key("Home");
    screen.settle();
    assert!(screen.in_view("line-0"));

    screen.resize(700, 700);
    screen.settle();
    within(&mut screen, 700.0);
    assert!(screen.in_view("add"));
  }
}

#[test]
fn menus_leave_room_beside_their_bar_while_they_scroll() {
  let (heard, many) = (Heard::default(), Signal::new(4));
  let (mut screen, _) = opens_at((40.0, 300.0), SIZE, {
    let (heard, many) = (heard.clone(), many.clone());
    move |_, menu| {
      let lines = lines(many.get()).map(|line| line.detail("Northwind client").on_select(heard.hears("line")));
      menu.lines(lines).separator().item(item("Add project").id("add"))
    }
  });
  screen.click("opens");
  screen.settle();
  let whole = right(&mut screen, "add");
  assert_eq!(right(&mut screen, "line-0"), whole);

  many.set(40);
  screen.settle();
  let bar = screen.bar_beside("line-0");
  assert!(right(&mut screen, "line-0") <= bar.x - 4.0);
  assert_eq!(right(&mut screen, "add"), whole);
  screen.picture("menus-bar");
  let line = screen.bounds("line-0");
  screen.click_at(line.x + line.width - 1.0, line.center().1, MouseButton::Left, 1);
  screen.settle();
  assert_eq!(heard.take(), ["line"]);

  screen.click("opens");
  screen.settle();
  assert!(right(&mut screen, "line-0") <= bar.x - 4.0, "opened anew");
  many.set(4);
  screen.settle();
  assert_eq!(right(&mut screen, "line-0"), whole);
}

#[test]
fn menus_scroll_everything_from_the_first_item_on_if_nothing_else_is_said() {
  let mut screen = opened(|_, menu| menu.child(note("Something to know").id("note")).items(lines(100)));
  assert!(screen.in_view("note"));
  screen.key("End");
  screen.settle();
  assert!(screen.in_view("line-99") && screen.in_view("note") && !screen.in_view("line-0"));
}

#[test]
fn menus_turn_a_switch_and_stay_open() {
  let on = Signal::new(true);
  let mut screen = opened({
    let on = on.clone();
    move |_, menu| {
      let turns = on.clone();
      menu
        .item(
          item("GitHub")
            .id("github")
            .beside("· 18")
            .switch(on.get())
            .on_select(move || turns.update(|on| *on = !*on)),
        )
        .item(item("Manage servers").opens())
    }
  });
  assert_eq!(screen.text("github"), "GitHub · 18");
  for (turn, is_on) in [("click", false), ("Enter", true), ("Space", false)] {
    match turn {
      "click" => screen.click("github"),
      key => screen.key(key),
    }
    assert_eq!(on.get_untracked(), is_on, "{turn} turns it once");
    let said = screen.said("github", "a11y_checked");
    assert_eq!(said.as_deref(), Some(if is_on { "true" } else { "false" }));
    assert!(screen.is_there("menu"));
  }
  // The switch itself, too.
  let (right, github) = (right(&mut screen, "github"), screen.bounds("github"));
  screen.click_at(right - 20.0, github.center().1, MouseButton::Left, 1);
  assert!(on.get_untracked());
}

fn helped(on: &Signal<bool>, heard: &Heard, name: &str) -> MenuItem {
  let turns = on.clone();
  let words = if on.get() { "Sign in" } else { "Cancel" };
  item(name)
    .id("figma")
    .leading(badge("Figma"))
    .helps(words, heard.hears(words))
    .switch(on.get())
    .on_select(move || turns.update(|on| *on = !*on))
}

#[test]
fn menus_help_with_a_press_on_the_line_and_turn_with_one_on_the_switch() {
  let (on, heard) = (Signal::new(true), Heard::default());
  let mut screen = opened({
    let (on, heard) = (on.clone(), heard.clone());
    move |_, menu| {
      menu
        .width(284.0)
        .item(helped(&on, &heard, "Figma"))
        .item(item("Manage servers").id("manage").opens())
    }
  });
  for words in ["Sign in", "Cancel"] {
    let is_on = on.get_untracked();
    assert_eq!(screen.text("figma"), format!("F Figma {words}"));
    let line = screen.bounds("figma");
    let (from, to, middle) = (line.x, line.x + line.width, line.center().1);
    let (upper, lower) = (line.y + 1.0, line.y + line.height - 1.0);
    let around = [
      (from + 1.0, middle),
      (from + 100.0, upper),
      (from + 100.0, lower),
      screen.bounds("figma-label").center(),
      screen.bounds("figma-detail").center(),
      (to - 8.0 - 28.0 - 8.0 - 1.0, middle),
    ];
    for (x, y) in around {
      screen.click_at(x, y, MouseButton::Left, 1);
      assert_eq!(heard.take(), [words], "at {x}, {y}");
    }
    screen.key("Enter");
    assert_eq!(heard.take(), [words]);
    screen.hold("Enter", 5);
    assert_eq!(heard.take(), [words], "one that is held does it once");
    assert_eq!(on.get_untracked(), is_on);

    for (x, y) in [(to - 1.0, middle), (to - 22.0, upper), (to - 40.0, lower)] {
      let before = on.get_untracked();
      screen.click_at(x, y, MouseButton::Left, 1);
      assert_eq!(on.get_untracked(), !before, "at {x}, {y}");
    }
    for turned in [is_on, !is_on] {
      screen.key("Space");
      assert_eq!(on.get_untracked(), turned);
    }
    let said = screen.said("figma", "a11y_checked");
    assert_eq!(said.as_deref(), Some(if is_on { "false" } else { "true" }));
    assert_eq!(heard.take(), [""; 0]);
    assert!(screen.is_there("menu"));
  }
}

#[test]
fn menus_help_with_words_that_are_never_cut() {
  let line = |name: &'static str| {
    let mut screen = opened(move |_, menu| {
      let (on, heard) = (Signal::new(true), Heard::default());
      menu.width(284.0).item(helped(&on, &heard, name)).item(
        item(name)
          .id("other")
          .leading(badge("Figma"))
          .switch(true)
          .trouble("Sign in"),
      )
    });
    assert_eq!(screen.sticks_out_of("menu"), [""; 0], "{name}");
    let of = |screen: &mut Screen, id: &str| {
      ["label", "detail"].map(|part| {
        let (line, part) = (screen.bounds(id), screen.bounds(&format!("{id}-{part}")));
        (part.x - line.x, part.y - line.y, part.width, part.height)
      })
    };
    let (own, other) = (of(&mut screen, "figma"), of(&mut screen, "other"));
    assert_eq!(own, other, "it stands where it does in every other line");
    (screen, own)
  };
  let (_, [_, whole]) = line("Figma");
  for name in [LONG, RIGHT_TO_LEFT] {
    let (mut screen, [_, words]) = line(name);
    assert_eq!(words, whole);
    screen.hover("figma-label");
    screen.wait(REST);
    assert_eq!(screen.texts().matches(name).count(), 3, "it is whole under the pointer");
  }
}

#[test]
fn menus_help_in_orange_or_quietly() {
  let mut sight = Sight::of(|ctx| {
    ctx.mount::<Opens>(Place {
      left: 40.0,
      top: 40.0,
      fills: Arc::new(|_, menu| {
        let helps = |id: &str| item("Figma").id(id.to_owned()).helps("Sign in", || {}).switch(true);
        menu
          .item(helps("orange"))
          .item(helps("quiet").quiet())
          .item(item("Figma").id("trouble").trouble("Sign in"))
          .item(item("Figma").id("soft").detail("Sign in"))
      }),
      behind: Heard::default(),
    })
  });
  sight.click("opens");
  sight.rest();
  for (own, other) in [("orange", "trouble"), ("quiet", "soft")] {
    for part in ["label", "detail"] {
      let colours = sight.colours(&format!("{own}-{part}"));
      assert_eq!(colours.len(), 1, "{own}-{part}");
      assert_eq!(colours, sight.colours(&format!("{other}-{part}")), "{own}-{part}");
    }
  }
  assert_ne!(sight.colours("orange-detail"), sight.colours("quiet-detail"));
}

struct WithSecond {
  handle: Handle,
  second: Handle,
  heard: Heard,
}

const EFFORTS: [&str; 3] = ["Low", "Medium", "High"];

#[derive(Clone)]
struct Said(Heard, f32, usize);

impl PartialEq for Said {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0.0, &other.0.0)
  }
}

impl Component for WithSecond {
  type Props = Said;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      handle: Handle::new(ctx),
      second: Handle::new(ctx),
      heard: ctx.props::<Said>().0.clone(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let efforts = EFFORTS.map(|effort| item(effort).id(effort).on_select(self.heard.hears(effort)));
    let more = (0..ctx.props::<Said>().2).map(|at| item(&format!("More {at}")).id(format!("more-{at}")));
    let second = menu(&self.second)
      .id("second")
      .width(160.0)
      .items(efforts.into_iter().chain(more));
    let menu = menu(&self.handle)
      .id("menu")
      .width(300.0)
      .items(lines(8))
      .separator()
      .opens(item("Effort").id("effort").detail("Medium"), second);
    Column::new()
      .padding_top(ctx.props::<Said>().1)
      .child(self.handle.on(menu_button("Opens")).id("opens").mount(ctx))
      .child(menu)
  }
}

#[test]
fn menus_open_a_second_one_over_them() {
  let heard = Heard::default();
  let said = Said(heard.clone(), 20.0, 0);
  let mut screen = Screen::of(SIZE, move |ctx| ctx.mount::<WithSecond>(said.clone()));
  for by_key in [false, true] {
    screen.click("opens");
    if by_key {
      screen.key("End");
      assert_eq!(screen.focus().as_deref(), Some("effort"));
      screen.key("Enter");
    } else {
      screen.click("effort");
    }
    screen.settle();
    let (menu, effort, second) = (screen.bounds("menu"), screen.bounds("effort"), screen.bounds("second"));
    assert_eq!(second.width, 160.0);
    assert_eq!(second.x + second.width, menu.x + menu.width);
    assert_eq!(second.y + second.height, effort.y - 4.0);
    assert_eq!(second.y + second.height, bottom(&mut screen, "High") + 4.0);
    assert_eq!(screen.focus().as_deref(), Some("Low"));
    screen.key("Esc");
    assert!(
      screen.is_there("menu") && !screen.is_there("second"),
      "Esc closes the one on top"
    );
    assert_eq!(screen.focus().as_deref(), Some("effort"));
    screen.key("Enter");
    screen.key("Down");
    screen.key("Enter");
    assert_eq!(heard.take(), ["Medium"]);
    assert!(!screen.is_there("second") && !screen.is_there("menu"));
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("opens"));
  }
}

#[test]
fn menus_leave_room_beside_the_bar_of_a_second_one() {
  let said = Said(Heard::default(), 20.0, 40);
  let mut screen = Screen::of(SIZE, move |ctx| ctx.mount::<WithSecond>(said.clone()));
  screen.click("opens");
  let renders = screen.renders(|screen| {
    screen.click("effort");
    screen.settle();
  });
  assert!(renders["Floats"] <= 2, "{renders:?}");
  let bar = screen.bar_beside("Low");
  assert!(right(&mut screen, "Low") <= bar.x - 4.0);
  screen.key("Esc");
  screen.key("Enter");
  screen.settle();
  assert!(right(&mut screen, "Low") <= bar.x - 4.0);
}

struct Pages {
  text: Signal<String>,
  page: Signal<Option<&'static str>>,
  has_all: Signal<bool>,
  heard: Heard,
}

impl Pages {
  fn new() -> Self {
    Self {
      text: Signal::new(String::new()),
      page: Signal::new(None),
      has_all: Signal::new(false),
      heard: Heard::default(),
    }
  }

  fn fills(self) -> impl Fn(&mut Ctx, Menu) -> Menu + Send + Sync + 'static {
    let keys = MenuKeys::new(ElementRef::new());
    move |ctx, menu| match self.page.get() {
      Some(agent) => self.page_of(ctx, agent, menu),
      None => {
        let text = self.text.get().to_lowercase();
        let models = ["Opus 5.6", "Sonnet 5.6", "Fable 5.2"].into_iter();
        let models = models.filter(|model| model.to_lowercase().contains(&text));
        let agents = ["Codex", "DeepSeek"].map(|agent| {
          let page = self.page.clone();
          item(agent)
            .id(agent)
            .opens()
            .keeps_open(true)
            .on_select(move || page.set(Some(agent)))
        });
        menu
          .keeps_focus(&keys)
          .child(search("Search models", &self.text, &keys).id("find"))
          .separator()
          .items(models.map(|model| item(model).id(model).on_select(self.heard.hears(model))))
          .items(agents)
      }
    }
  }

  fn page_of(&self, ctx: &mut Ctx, agent: &str, menu: Menu) -> Menu {
    let (page, has_all) = (self.page.clone(), self.has_all.clone());
    let many = if has_all.get() { 7 } else { 3 };
    let more = more(&Words::of(ctx), (!has_all.get()).then_some(4)).id("more");
    let menu = menu
      .back(ctx, "back", agent, [], move || {
        if page.get_untracked().is_some() {
          page.set(None);
        }
      })
      .items(lines(many));
    menu.item(more.on_select(move || has_all.update(|all| *all = !*all)))
  }
}

#[test]
fn menus_keep_the_focus_in_their_search() {
  let pages = Pages::new();
  let (text, heard) = (pages.text.clone(), pages.heard.clone());
  let mut screen = opened(pages.fills());
  assert_eq!(screen.focus().as_deref(), Some("find"));
  screen.write("5.6");
  assert!(screen.is_there("Sonnet 5.6") && !screen.is_there("Fable 5.2"));
  screen.key("Down");
  assert_eq!(screen.focus().as_deref(), Some("find"));
  screen.key("Enter");
  assert_eq!(heard.take(), ["Sonnet 5.6"]);
  assert!(!screen.is_there("menu"));
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("opens"));
  assert_eq!(text.get_untracked(), "");

  screen.key("Enter");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("find"));
  assert_eq!(screen.value("find"), "");
  screen.key("Enter");
  assert_eq!(heard.take(), ["Opus 5.6"], "it begins with the first one again");
}

#[test]
fn menus_hear_nothing_of_enter_where_their_search_finds_nothing() {
  let (text, keys) = (Signal::new(String::new()), MenuKeys::new(ElementRef::new()));
  let heard = Heard::default();
  let (types, takes) = (text.clone(), heard.hears("taken"));
  let mut screen = opened(move |_, menu| {
    let menu = menu
      .keeps_focus(&keys)
      .child(search("Search models", &types, &keys).id("find"));
    match types.get().as_str() {
      "" | "opus" => menu.item(item("Opus 5.6").on_select(takes.clone())),
      _ => menu.child(note("No model found")),
    }
  });
  for enter in ["Enter", "Shift+Enter", "Ctrl+Enter"] {
    screen.write("zzz");
    screen.key(enter);
    screen.key(enter);
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("find"), "{enter}");
    for left in ["zz", "z", ""] {
      screen.key("Backspace");
      assert_eq!(text.get_untracked(), left, "{enter}");
    }
  }
  assert_eq!(heard.take(), Vec::<String>::new());
  screen.write("opus");
  screen.key("Enter");
  assert_eq!(heard.take(), ["taken"]);
  screen.settle();
  screen.key("Enter");
  screen.settle();
  screen.write("zzz");
  screen.key("Enter");
  screen.key("Esc");
  screen.settle();
  assert!(!screen.is_there("menu"));
  assert_eq!(screen.focus().as_deref(), Some("opens"));
}

#[test]
fn menus_open_on_the_line_that_is_chosen() {
  let is_switch = Signal::new(false);
  let mut screen = opened({
    let is_switch = is_switch.clone();
    move |_, menu| {
      let work = item("Claude Code").id("work").named("Work").checked(false);
      let team = item("DeepSeek").id("team").named("Team");
      menu.item(work).item(match is_switch.get() {
        true => team.switch(true),
        false => team.checked(true),
      })
    }
  });
  assert_eq!(screen.focus().as_deref(), Some("team"));
  for (id, agent, account) in [("work", "Claude Code", "Work"), ("team", "DeepSeek", "Team")] {
    let heard = ["a11y_name", "a11y_description"].map(|of| screen.said(id, of));
    assert_eq!(heard, [Some(agent.to_owned()), Some(account.to_owned())]);
  }
  screen.key("Esc");
  is_switch.set(true);
  screen.settle();
  screen.click("opens");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("work"), "one that is on is not the one");
}

#[test]
fn menus_open_a_page_in_their_place_and_lead_back() {
  let pages = Pages::new();
  let page = pages.page.clone();
  let mut screen = opened(pages.fills());
  let menu = screen.bounds("menu");
  for back in ["Left", "click", "Enter"] {
    match back {
      "click" => screen.click("Codex"),
      "Left" => {
        for _ in 0..3 {
          screen.key("Down");
        }
        screen.key("Enter");
      }
      // The keys go on from where one left the page before.
      _ => screen.key("Enter"),
    }
    screen.settle();
    assert!(screen.is_there("line-2") && !screen.is_there("find") && !screen.is_there("line-3"));
    let there = screen.bounds("menu");
    assert_eq!((there.x, there.y, there.width), (menu.x, menu.y, menu.width));
    // After a press it is on what lies under the pointer.
    let begins = if back == "click" { "more" } else { "back" };
    assert_eq!(screen.focus().as_deref(), Some(begins));
    match back {
      "click" => screen.click("back"),
      key => screen.key(key),
    }
    screen.settle();
    assert_eq!(page.get_untracked(), None, "{back}");
    assert_eq!(screen.focus().as_deref(), Some("find"), "{back}");
  }

  screen.click("Codex");
  screen.settle();
  assert_eq!(screen.text("more-label"), "Show more · 4");
  screen.wait(DOUBLE);
  screen.click("more");
  assert!(screen.is_there("line-6"));
  assert_eq!(screen.text("more-label"), "Show less");
  screen.key("Esc");
  assert!(!screen.is_there("menu"));
  screen.click("opens");
  screen.settle();
  assert!(screen.is_there("find"), "it opens at its first page");
  assert_eq!(screen.focus().as_deref(), Some("find"));
}

#[test]
fn menus_close_with_the_first_esc_though_a_tooltip_is_shown() {
  let mut screen = opened(Pages::new().fills());
  screen.click("Codex");
  screen.hover("back");
  screen.wait(REST);
  assert!(screen.shows("Back from Codex"));
  screen.key("Esc");
  screen.settle();
  assert!(!screen.is_there("menu"));
  assert_eq!(screen.focus().as_deref(), Some("opens"));
}

#[test]
fn menus_move_in_the_search_with_the_left_arrow() {
  let pages = Pages::new();
  let text = pages.text.clone();
  let mut screen = opened(pages.fills());
  screen.write("ps");
  screen.key("Left");
  screen.write("u");
  assert_eq!(text.get_untracked(), "pus");
}

#[test]
fn menus_close_and_give_the_focus_back() {
  let heard = Heard::default();
  let (mut screen, behind) = opens_at((40.0, 40.0), SIZE, {
    let heard = heard.clone();
    move |_, menu| menu.item(item("Rename").id("rename").on_select(heard.hears("rename")))
  });
  for way in ["choice", "Enter", "Esc", "beside", "on what is behind"] {
    screen.click("opens");
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("rename"), "{way}");
    match way {
      "choice" => screen.click("rename"),
      "beside" => screen.click_at(600.0, 500.0, MouseButton::Left, 1),
      "on what is behind" => screen.click("behind"),
      key => screen.key(key),
    }
    screen.settle();
    assert!(!screen.is_there("menu"), "{way}");
    assert_eq!(screen.focus().as_deref(), Some("opens"), "{way}");
    assert_eq!(!heard.take().is_empty(), matches!(way, "choice" | "Enter"), "{way}");
    assert_eq!(behind.take(), [""; 0], "{way}");
  }
}

#[test]
fn menus_leave_the_focus_where_it_was_and_esc_leads_to_their_button() {
  let (mut screen, _) = opens_at((40.0, 40.0), SIZE, |_, menu| menu.item(item("Rename").id("rename")));
  for (way, focus) in [("choice", "behind"), ("beside", "behind"), ("Esc", "opens")] {
    screen.click("behind");
    screen.click("opens");
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("rename"), "{way}");
    match way {
      "choice" => screen.click("rename"),
      "beside" => screen.click_at(600.0, 500.0, MouseButton::Left, 1),
      key => screen.key(key),
    }
    screen.settle();
    assert!(!screen.is_there("menu"), "{way}");
    assert_eq!(screen.focus().as_deref(), Some(focus), "{way}");
  }
}

#[test]
fn menus_open_on_the_line_that_is_ticked() {
  let ticked = |number| lines(100).enumerate().map(move |(at, line)| line.checked(at == number));
  let mut screen = opened(move |_, menu| menu.lines(ticked(70)));
  assert_eq!(screen.focus().as_deref(), Some("line-70"));
  assert!(screen.in_view("line-70"));
  screen.scroll("line-70", -10_000.0);
  screen.settle();
  assert!(
    !screen.in_view("line-70"),
    "it is brought into view only as the menu opens"
  );
  screen.key("Esc");
  screen.click("opens");
  screen.settle();
  assert!(screen.in_view("line-70"));
}

#[derive(Clone)]
struct Leaves {
  is_there: Signal<bool>,
  menu: Place,
}

impl PartialEq for Leaves {
  fn eq(&self, other: &Self) -> bool {
    self.is_there.id() == other.is_there.id() && self.menu == other.menu
  }
}

struct Goes {
  _listening: Listening,
}

impl Component for Goes {
  type Props = Leaves;

  fn create(ctx: &mut Ctx) -> Self {
    let Leaves { is_there, menu } = ctx.props::<Leaves>().clone();
    ctx.provide(OnPage(Memo::new(move || is_there.get())));
    let hears = menu.behind.hears("the page");
    let listening = keys::on_page(ctx, "Ctrl+N", move || {
      hears();
      true
    });
    Self { _listening: listening }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let place = ctx.props::<Leaves>().menu.clone();
    ctx.mount::<Opens>(place)
  }
}

#[test]
fn menus_close_when_what_they_stand_in_leaves_the_page() {
  let (is_there, behind) = (Signal::new(true), Heard::default());
  let leaves = Leaves {
    is_there: is_there.clone(),
    menu: Place {
      left: 40.0,
      top: 40.0,
      fills: Arc::new(|_, menu| menu.item(item("Rename").id("rename"))),
      behind: behind.clone(),
    },
  };
  let mut screen = Screen::of(SIZE, move |ctx| {
    ctx.mount_keyed_offstage::<Goes>("goes", leaves.clone(), leaves.is_there.get())
  });
  screen.click("opens");
  screen.settle();
  screen.key("Ctrl+N");
  assert!(screen.is_there("rename") && behind.take().is_empty());
  is_there.set(false);
  screen.settle();
  assert!(!screen.is_there("opens") && !screen.is_there("rename"));
  screen.key("Ctrl+N");
  assert_eq!(behind.take(), ["the page"], "no menu keeps a key that nobody sees");
  is_there.set(true);
  screen.settle();
  assert!(screen.is_there("opens") && !screen.is_there("rename"));
  screen.click("opens");
  screen.settle();
  assert!(screen.is_there("rename"));
}

struct TakenAway {
  handle: Handle,
  second: Handle,
  _listening: Listening,
}

#[derive(Clone)]
struct HasMenus {
  first: Signal<bool>,
  second: Signal<bool>,
  behind: Heard,
}

impl PartialEq for HasMenus {
  fn eq(&self, other: &Self) -> bool {
    (self.first.id(), self.second.id()) == (other.first.id(), other.second.id())
  }
}

impl Component for TakenAway {
  type Props = HasMenus;

  fn create(ctx: &mut Ctx) -> Self {
    let hears = ctx.props::<HasMenus>().behind.hears("the page");
    let listening = keys::on_page(ctx, "Ctrl+N", move || {
      hears();
      true
    });
    Self {
      handle: Handle::new(ctx),
      second: Handle::new(ctx),
      _listening: listening,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let has = ctx.props::<HasMenus>().clone();
    if !has.first.get() {
      return Column::new();
    }
    let first = menu(&self.handle).item(item("Rename").id("rename"));
    let second = menu(&self.second).item(item("Low").id("low"));
    let first = match has.second.get() {
      true => first.opens(item("Effort").id("effort"), second),
      false => first,
    };
    let button = self.handle.on(menu_button("Opens")).id("opens").mount(ctx);
    Column::new().padding_top(20.0).child(button).child(first)
  }
}

#[test]
fn menus_that_are_taken_away_while_they_are_open_are_closed() {
  for (opens_second, takes_only_second) in [(false, false), (true, false), (true, true)] {
    let has = HasMenus {
      first: Signal::new(true),
      second: Signal::new(true),
      behind: Heard::default(),
    };
    let taken = if takes_only_second { &has.second } else { &has.first };
    let mut screen = Screen::of(SIZE, {
      let has = has.clone();
      move |ctx| ctx.mount::<TakenAway>(has.clone())
    });
    screen.click("opens");
    if opens_second {
      screen.click("effort");
    }
    screen.settle();
    screen.key("Ctrl+N");
    assert_eq!(screen.is_there("low"), opens_second);
    assert!(screen.is_there("rename") && has.behind.take().is_empty());

    taken.set(false);
    screen.settle();
    assert_eq!(screen.is_there("rename"), takes_only_second);
    if takes_only_second {
      screen.key("Esc");
      screen.settle();
    }
    screen.key("Ctrl+N");
    assert_eq!(has.behind.take(), ["the page"], "no menu keeps a key that nobody sees");

    taken.set(true);
    screen.settle();
    assert!(!screen.is_there("rename"));
    screen.click("opens");
    screen.settle();
    assert!(screen.is_there("effort") && !screen.is_there("low"));
  }
}

#[test]
fn menus_are_still_drawn_until_the_frame_after_they_were_closed() {
  let made: Arc<OnceLock<Handle>> = Arc::default();
  let has_menu = Signal::new(true);
  let mut screen = Screen::of(SIZE, {
    let (made, has_menu) = (made.clone(), has_menu.clone());
    move |ctx| {
      let handle = made.get_or_init(|| Handle::new(ctx));
      let button = handle.on(menu_button("Opens")).id("opens").mount(ctx);
      let menu = has_menu.get().then(|| menu(handle).items(lines(3)));
      Column::new().child(button).with_children(menu).into()
    }
  });
  let handle = made.get().unwrap();
  assert!(!handle.is_open_or_still_drawn());
  screen.click("opens");
  screen.settle();
  assert!(screen.is_there("line-0"));
  screen.before_the_next_frame(|_| {
    handle.close();
    assert!(handle.is_open_or_still_drawn());
  });
  assert!(!handle.is_open_or_still_drawn());

  screen.click("opens");
  screen.settle();
  assert!(handle.is_open_or_still_drawn());
  has_menu.set(false);
  screen.settle();
  assert!(!handle.is_open_or_still_drawn(), "nothing of it is left to draw");
}

#[test]
fn menus_go_through_a_hundred_lines_without_drawing_the_page() {
  let mut screen = opened(|_, menu| menu.items(lines(100)));
  let renders = screen.renders(|screen| screen.key("Down"));
  assert!(!renders.contains_key("Opens"), "{renders:?}");
  let renders = screen.renders(|screen| screen.hover("line-3"));
  assert!(!renders.contains_key("Opens"), "{renders:?}");
}
