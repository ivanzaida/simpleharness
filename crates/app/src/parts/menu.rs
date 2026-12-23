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

pub const WIDTH: f32 = 280.0;
pub const WIDE: f32 = 320.0;

#[derive(Clone)]
pub struct Handle {
  open: Signal<bool>,
  button: ElementRef,
  at: Signal<Option<(f32, f32)>>,
  _covers: Arc<Covering>,
}

impl PartialEq for Handle {
  fn eq(&self, other: &Self) -> bool {
    self.open.id() == other.open.id()
  }
}

impl Handle {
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

  pub fn is_open(&self) -> bool {
    self.open.get()
  }

  pub fn on(&self, button: Button) -> Button {
    let handle = self.clone();
    button.ref_element(self.button.clone()).on_click(move |_| {
      set(&handle.at, None);
      handle.open.set(!handle.open.get_untracked());
    })
  }

  pub fn open_at(&self, point: (f32, f32)) {
    set(&self.at, Some(point));
    self.open.set(true);
  }

  pub fn close(&self) {
    set(&self.open, false);
  }
}

/// What stands in it is made even while it is closed. Where that is much, put it in only while `handle.is_open()`.
pub fn menu(handle: &Handle) -> Menu {
  Menu::new(handle.open.clone(), handle.button.clone()).at(handle.at.get())
}

pub fn item(label: &str) -> MenuItem {
  MenuItem::new(label)
}

pub fn choice(symbol_name: &'static str, name: &str, says: &str) -> MenuItem {
  let words = Column::new()
    .align_items(Alignment::Start)
    .spacing(Space::Xs)
    .child(Text::new(name).variant(Type::Label))
    .child(Text::new(says).variant(Type::Caption.wrapped()).color(Shade::Soft));
  MenuItem::new(name).leading(symbol(symbol_name)).content(words)
}

/// The menu needs `.keeps_focus(keys)` with the same `keys`, or the arrow keys do not move through it.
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

pub fn note(text: &str) -> Element {
  Text::new(text)
    .variant(Type::Label.wrapped())
    .color(Shade::Soft)
    .padding_horizontal(Space::Sm)
    .padding_vertical(Space::Xs)
    .into()
}

pub fn trouble(text: &str) -> Element {
  Text::new(text)
    .variant(Type::Label.wrapped())
    .color(Shade::Attention)
    .padding_horizontal(Space::Sm)
    .padding_vertical(Space::Xs)
    .into()
}
