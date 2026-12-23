//! Menus. A component that has one makes a [`Handle`] in `create`, gives it to its button and puts [`menu`] beside that.

use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::app::events::KeyboardEvent;
use lurq::components::{Column, Text};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::node::Element;
use lurq::ui::{Button, Input, InputSize, Menu, MenuItem, MenuKeys};

use crate::desk::Desk;
use crate::keys::Covering;
use crate::parts::controls::symbol;
use crate::signals::set;
use crate::theme::{Shade, Space, Type};

/// How wide menus are. One that lists accounts or projects is wider.
pub const WIDTH: f32 = 280.0;
pub const WIDE: f32 = 320.0;

/// A menu that can be opened. While it is open the page behind it hears no key.
#[derive(Clone)]
pub struct Handle {
  open: Signal<bool>,
  button: ElementRef,
  /// Where the pointer was, for a menu that belongs to no button.
  at: Signal<Option<(f32, f32)>>,
  _covers: Arc<Covering>,
}

/// Two are the same only if they are one.
impl PartialEq for Handle {
  fn eq(&self, other: &Self) -> bool {
    self.open.id() == other.open.id()
  }
}

impl Handle {
  /// In `create`.
  pub fn new(ctx: &mut Ctx) -> Self {
    let open = Signal::new(false);
    let covers = Desk::of(ctx).keys.covers(open.clone());
    Self {
      open,
      button: ElementRef::new(),
      at: Signal::new(None),
      _covers: Arc::new(covers),
    }
  }

  /// Reads a signal.
  pub fn is_open(&self) -> bool {
    self.open.get()
  }

  /// Makes a button open it. The menu stands at this button.
  pub fn on(&self, button: Button) -> Button {
    let handle = self.clone();
    button.ref_element(self.button.clone()).on_click(move |_| {
      set(&handle.at, None);
      handle.open.set(!handle.open.get_untracked());
    })
  }

  /// Opens it at the pointer, as after a press with the right button.
  pub fn open_at(&self, point: (f32, f32)) {
    set(&self.at, Some(point));
    self.open.set(true);
  }

  pub fn close(&self) {
    set(&self.open, false);
  }
}

/// The menu of a handle: `menu(&handle).item(item("Rename").on_select(..))`. Put it in only while `handle.is_open()`, or
/// always: it shows nothing while it is closed, but what stands in it is made all the same.
pub fn menu(handle: &Handle) -> Menu {
  Menu::new(handle.open.clone(), handle.button.clone()).at(handle.at.get())
}

/// Something to choose. lurq has the rest: `.icon(..)`, `.detail(..)`, `.checked(..)`, `.unavailable(..)`.
pub fn item(label: &str) -> MenuItem {
  MenuItem::new(label)
}

/// Something to choose with a line that says what it means, as a mode has.
pub fn choice(symbol_name: &'static str, name: &str, says: &str) -> MenuItem {
  let words = Column::new()
    .align_items(Alignment::Start)
    .spacing(Space::Xs)
    .child(Text::new(name).variant(Type::Label))
    .child(Text::new(says).variant(Type::Caption.wrapped()).color(Shade::Soft));
  MenuItem::new(name).leading(symbol(symbol_name)).content(words)
}

/// The line on top in which one searches a menu. It keeps the focus while the arrow keys move through the entries, for
/// which the menu gets `.keeps_focus(keys)`.
pub fn search(placeholder: &str, text: &Signal<String>, keys: &MenuKeys) -> Element {
  let keys = keys.clone();
  let field = Input::new(text.clone())
    .label(placeholder)
    .placeholder(placeholder)
    .icon("search")
    .size(InputSize::Sm)
    .full_width(true);
  Column::new()
    .on_key_down(move |event: KeyboardEvent| {
      keys.key_down(&event);
    })
    .child(field)
    .into()
}

/// A line that says something and is not chosen.
pub fn note(text: &str) -> Element {
  Text::new(text)
    .variant(Type::Label.wrapped())
    .color(Shade::Soft)
    .padding_horizontal(Space::Sm)
    .padding_vertical(Space::Xs)
    .into()
}

/// The same where something is wrong.
pub fn trouble(text: &str) -> Element {
  Text::new(text)
    .variant(Type::Label.wrapped())
    .color(Shade::Attention)
    .padding_horizontal(Space::Sm)
    .padding_vertical(Space::Xs)
    .into()
}
