use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{MouseButton, MouseEvent};
use lurq::components::{Column, Row};
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use lurq::ui::MenuKeys;
use simpleharness_link::settings::Theme;
use simpleharness_ui::controls::{menu_button, quiet};
use simpleharness_ui::dialog::{buttons, dialog, says};
use simpleharness_ui::dialogs::{Dialogs, Opened, Own};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{Handle, item, menu, more, search};
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::rows::{ChatRow, button};
use simpleharness_ui::window::{Around, chrome, pressable, title_bar};

use super::{Heard, SIZE, lines, opened};
use crate::support::Screen;

struct Chat {
  handle: Handle,
  on_menu: Arc<dyn Fn((f32, f32)) + Send + Sync>,
}

impl Component for Chat {
  type Props = &'static str;

  fn create(ctx: &mut Ctx) -> Self {
    let handle = Handle::new(ctx);
    let opens = handle.clone();
    Self {
      handle,
      on_menu: Arc::new(move |point| opens.open_at(point)),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let name = *ctx.props::<&'static str>();
    let menu = menu(&self.handle)
      .id(format!("menu-of-{name}"))
      .width(200.0)
      .item(item("Rename").id(format!("rename-{name}")));
    let more = self
      .handle
      .on(button(ctx, "ellipsis", "More"))
      .id(format!("more-{name}"));
    let chat = ChatRow {
      id: name.into(),
      name: name.to_owned(),
      elsewhere: None,
      mark: None,
      agent: None,
      next_message: None,
      age: String::new(),
      is_selected: false,
      menu: Some(more.mount(ctx)),
      renaming: None,
      on_click: Arc::new(|| {}),
      on_menu: self.on_menu.clone(),
    };
    Column::new()
      .width(230.0)
      .child(chat.with_open_menu(self.handle.is_open()))
      .child(menu)
  }
}

struct Button {
  handle: Handle,
}

impl Component for Button {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      handle: Handle::new(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let menu = menu(&self.handle)
      .id("menu-of-button")
      .width(200.0)
      .item(item("One").id("one"));
    Row::new()
      .child(self.handle.on(menu_button("Opens")).id("button").mount(ctx))
      .child(menu)
  }
}

fn chats(ctx: &mut Ctx) -> Element {
  let [first, other, silent] = ["first", "other", "silent"].map(|name| ctx.mount_keyed::<Chat>(name, name));
  let button = ctx.mount::<Button>(());
  // What is around it does not hear that it is pressed.
  let silent = Row::new()
    .on_mouse_down(|event: MouseEvent| event.stop_propagation())
    .child(silent);
  Column::new()
    .size(SIZE.0 as f32, SIZE.1 as f32)
    .child(Row::new().child(first).child(other).child(button))
    .child(Row::new().padding_top(300.0).child(silent))
    .into()
}

fn open(screen: &Screen) -> Vec<String> {
  let mut menus = screen.ids("menu-of-");
  // One that scrolls has another id beside its own.
  menus.retain(|id| !id.ends_with("-scroll"));
  menus
}

#[test]
fn menus_at_the_pointer_close_the_one_that_was_open() {
  let mut screen = Screen::of(SIZE, chats);
  for before in ["first", "button"] {
    match before {
      "button" => screen.click("button"),
      chat => screen.right_click(chat),
    }
    screen.settle();
    assert_eq!(open(&screen), [format!("menu-of-{before}")]);
    for chat in ["other", "silent"] {
      screen.right_click(chat);
      screen.settle();
      assert_eq!(open(&screen), [format!("menu-of-{chat}")], "after that of {before}");
      assert_eq!(screen.focus(), Some(format!("rename-{chat}")));
    }
    screen.key("Esc");
    screen.settle();
    assert_eq!(open(&screen), [""; 0]);
  }
  screen.right_click("first");
  let menu = screen.bounds("menu-of-first");
  let (x, y) = screen.bounds("first").center();
  screen.click_at(x - 10.0, y - 5.0, MouseButton::Right, 1);
  screen.settle();
  let moved = screen.bounds("menu-of-first");
  assert_eq!((moved.x, moved.y), (menu.x - 10.0, menu.y - 5.0));
}

#[test]
fn menus_close_for_a_press_beside_them_but_not_of_the_wheel() {
  let mut screen = Screen::of(SIZE, chats);
  for button in [MouseButton::Middle, MouseButton::Left, MouseButton::Right] {
    for of in ["first", "button"] {
      match of {
        "button" => screen.click("button"),
        chat => screen.right_click(chat),
      }
      screen.settle();
      let menu = screen.bounds(&format!("menu-of-{of}"));
      let (x, y) = menu.center();
      if button != MouseButton::Left {
        screen.click_at(x, y, button, 1);
        screen.settle();
        assert_eq!(open(&screen).len(), 1, "{button:?} in that of {of}");
      }
      screen.click_at(x, menu.y + menu.height + 100.0, button, 1);
      screen.settle();
      let stays = usize::from(button == MouseButton::Middle);
      assert_eq!(open(&screen).len(), stays, "{button:?} beside that of {of}");
      screen.key("Esc");
      screen.settle();
      assert_eq!(open(&screen), [""; 0]);
    }
  }
}

#[derive(Clone)]
struct Page(Around<Own>);

impl PartialEq for Page {
  fn eq(&self, other: &Self) -> bool {
    self.0.theme.id() == other.0.theme.id()
  }
}

struct Window(Around<Own>);

impl Component for Window {
  type Props = Page;

  fn create(ctx: &mut Ctx) -> Self {
    let Page(around) = ctx.props::<Page>().clone();
    around.provide(ctx);
    Self(around)
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let bar = Row::new().child(pressable::<Own>(quiet("Details").id("details")));
    self.0.window(ctx, chrome(title_bar::<Own>(bar)), chats)
  }
}

#[test]
fn menus_close_for_a_right_press_in_the_title_bar() {
  let mut screen = Screen::of_window::<Window>(Theme::Dark, SIZE, Page);
  for on_control in [false, true] {
    screen.click("button");
    assert!(screen.is_there("menu-of-button"));
    match on_control {
      true => screen.right_click("details"),
      false => screen.click_at(600.0, 20.0, MouseButton::Right, 1),
    }
    assert!(!screen.is_there("menu-of-button"), "{on_control}");
  }
}

struct Asks(Dialogs<Own>);

impl Component for Asks {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self(Dialogs::of(ctx))
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    let dialogs = self.0.clone();
    let draws = |ctx: &mut Ctx, opened: Opened<Own>| {
      let button = ctx.mount::<Button>(());
      dialog(ctx, &opened, "Add server")
        .child(says("Every agent can use it.").id("says"))
        .child(button)
        .footer(buttons([quiet("Cancel")]))
        .id("dialog")
        .into()
    };
    let own = Own { name: "asks", draws };
    Column::new().child(quiet("Asks").id("asks").on_click(move |_| dialogs.open(own)))
  }
}

#[test]
fn menus_in_a_dialog_close_for_a_right_press_beside_them() {
  let mut screen = Screen::of((900, 600), |ctx| ctx.mount::<Asks>(()));
  screen.click("asks");
  for place in ["in the dialog", "beside it"] {
    screen.click("button");
    screen.settle();
    assert_eq!(open(&screen), ["menu-of-button"]);
    match place {
      "beside it" => screen.click_at(20.0, 20.0, MouseButton::Right, 1),
      _ => screen.right_click("says"),
    }
    screen.settle();
    assert_eq!(open(&screen), [""; 0], "{place}");
    assert!(screen.is_there("dialog"), "{place}");
    assert_eq!(screen.focus().as_deref(), Some("button"), "{place}");
  }
}

struct Leads {
  accounts: Handle,
  models: Handle,
}

impl Component for Leads {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      accounts: Handle::new(ctx),
      models: Handle::new(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let button = |ctx: &mut Ctx, handle: &Handle, id: &str| handle.on(menu_button(id)).id(id.to_owned()).mount(ctx);
    let (accounts, models) = (
      button(ctx, &self.accounts, "accounts"),
      button(ctx, &self.models, "models"),
    );
    let [by_line, by_button, by_pointer] = [(); 3].map(|()| self.models.clone());
    let menu_of_accounts = menu(&self.accounts).id("menu-of-accounts").items([
      item("Work").id("work"),
      item("Northwind client")
        .id("northwind")
        .on_select(move || by_line.open()),
    ]);
    let menu_of_models = menu(&self.models)
      .id("menu-of-models")
      .items([item("Opus 5.6").id("opus"), item("Haiku 5.5").id("haiku")]);
    let elsewhere = quiet("Elsewhere").id("elsewhere").on_click(move |_| by_button.open());
    Column::new()
      .size(SIZE.0 as f32, SIZE.1 as f32)
      .on_mouse_click(MouseButton::Right, move |event: MouseEvent| {
        by_pointer.open_at((event.x, event.y));
      })
      .child(Row::new().child(accounts).child(elsewhere))
      .child(Row::new().padding_start(300.0).child(models))
      .child(menu_of_accounts)
      .child(menu_of_models)
  }
}

#[test]
fn menus_open_from_elsewhere_as_by_a_press_on_their_button() {
  let mut screen = Screen::of(SIZE, |ctx| ctx.mount::<Leads>(()));
  screen.click("models");
  screen.settle();
  let at_its_button = screen.bounds("menu-of-models");
  let focus = screen.focus();
  assert_eq!(focus.as_deref(), Some("opus"));
  for way in ["a press", "a line", "the keys", "one that was at the pointer"] {
    screen.key("Esc");
    screen.settle();
    assert_eq!(open(&screen), [""; 0], "{way}");
    match way {
      "a press" => screen.click("elsewhere"),
      "one that was at the pointer" => {
        screen.click_at(500.0, 400.0, MouseButton::Right, 1);
        screen.settle();
        assert_ne!(screen.bounds("menu-of-models"), at_its_button);
        screen.key("Esc");
        screen.settle();
        screen.click("elsewhere");
      }
      _ => {
        screen.click("accounts");
        screen.settle();
        assert_eq!(open(&screen), ["menu-of-accounts"]);
        match way {
          "a line" => screen.click("northwind"),
          _ => ["Down", "Enter"].into_iter().for_each(|key| screen.key(key)),
        }
      }
    }
    screen.settle();
    assert_eq!(open(&screen), ["menu-of-models"], "{way}");
    assert_eq!(screen.bounds("menu-of-models"), at_its_button, "{way}");
    assert_eq!(screen.focus(), focus, "{way}");
    screen.key("Down");
    assert_eq!(screen.focus().as_deref(), Some("haiku"), "{way}");
  }
  screen.key("Esc");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("elsewhere"));
}

#[test]
fn menus_hear_no_second_press_of_a_double_click_on_a_line_that_the_first_one_has_brought() {
  let into = [(0.5, 0.5), (0.01, 0.5), (0.99, 0.5), (0.5, 0.05), (0.5, 0.95)];
  for (across, down) in into {
    let (heard, has_all) = (Heard::default(), Signal::new(false));
    let (chosen, all) = (heard.clone(), has_all.clone());
    let mut screen = opened(move |ctx, menu| {
      let (own, turns) = (all.get(), all.clone());
      let lines = lines(if own { 6 } else { 2 }).enumerate();
      let chosen = chosen.clone();
      let lines = lines.map(move |(at, line)| line.on_select(chosen.hears(&format!("line {at}"))));
      let more = more(&Words::of(ctx), (!own).then_some(4)).id("more");
      menu.lines(lines).item(more.on_select(move || turns.set(!own)))
    });
    let more = screen.bounds("more");
    let (x, y) = (more.x + more.width * across, more.y + more.height * down);
    let press = |screen: &mut Screen| {
      screen.click_at(x, y, MouseButton::Left, 1);
      screen.settle();
    };
    press(&mut screen);
    press(&mut screen);
    assert!(
      screen.is_there("menu") && has_all.get_untracked(),
      "at {across}, {down}"
    );
    assert_eq!(heard.take(), [""; 0], "at {across}, {down}");
    screen.wait(DOUBLE);
    press(&mut screen);
    assert_eq!(heard.take(), ["line 2"], "at {across}, {down}");
    assert!(!screen.is_there("menu"));
  }
}

#[test]
fn menus_hear_the_second_press_on_the_same_line() {
  let heard = Heard::default();
  let chosen = heard.clone();
  let mut screen = opened(move |_, menu| {
    let line = item("Line").id("line").keeps_open(true);
    menu.item(line.on_select(chosen.hears("line")))
  });
  screen.click("line");
  screen.click("line");
  assert_eq!(heard.take(), ["line", "line"]);
}

struct Models {
  handle: Handle,
  effort: Handle,
  keys: MenuKeys,
  text: Signal<String>,
}

impl Component for Models {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      handle: Handle::new(ctx),
      effort: Handle::new(ctx),
      keys: MenuKeys::new(ElementRef::new()),
      text: Signal::new(String::new()),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let efforts = menu(&self.effort)
      .id("efforts")
      .width(160.0)
      .items(["Low", "High"].map(item));
    let menu = menu(&self.handle)
      .id("models")
      .width(300.0)
      .keeps_focus(&self.keys)
      .child(search("Search models", &self.text, &self.keys).id("find"))
      .separator()
      .items(lines(6))
      .opens(item("Effort").id("effort"), efforts);
    Column::new()
      .child(self.handle.on(menu_button("Opens")).id("opens").mount(ctx))
      .child(menu)
  }
}

#[test]
fn menus_close_the_second_one_after_a_press_on_the_search_or_on_its_symbol() {
  let mut screen = Screen::of(SIZE, |ctx| ctx.mount::<Models>(()));
  screen.click("opens");
  screen.settle();
  let field = screen.bounds("find");
  let (symbol, text) = (field.x + 16.0, field.center().0);
  for x in [text, symbol] {
    screen.click("effort");
    screen.settle();
    assert!(screen.is_there("efforts"));
    screen.click_at(x, field.center().1, MouseButton::Left, 1);
    screen.settle();
    assert!(screen.is_there("models") && !screen.is_there("efforts"), "at {x}");
    assert_eq!(screen.focus().as_deref(), Some("find"), "at {x}");
  }
}
