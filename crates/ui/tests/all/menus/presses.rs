use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{MouseButton, MouseEvent};
use lurq::components::{Column, Row};
use lurq::node::Element;
use simpleharness_link::settings::Theme;
use simpleharness_ui::controls::{menu_button, quiet};
use simpleharness_ui::dialog::{buttons, dialog, says};
use simpleharness_ui::dialogs::{Dialogs, Opened, Own};
use simpleharness_ui::menu::{Handle, item, menu};
use simpleharness_ui::rows::{ChatRow, button};
use simpleharness_ui::window::{Around, chrome, pressable, title_bar};

use super::SIZE;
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
    let more = self.handle.on(button("ellipsis", "More")).id(format!("more-{name}"));
    let chat = ChatRow {
      id: name.into(),
      name: name.to_owned(),
      mark: None,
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
fn menus_close_for_a_press_of_any_button_beside_them() {
  let mut screen = Screen::of(SIZE, chats);
  for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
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
      assert_eq!(open(&screen), [""; 0], "{button:?} beside that of {of}");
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
