use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::KeyboardEvent;
use lurq::app::theme::IconSize;
use lurq::components::{Column, Text};
use lurq::core::Signal;
use lurq::node::{Element, Outline};
use lurq::ui::{
  Button, ButtonSize, ButtonVariant, Field, FieldControl, Icon, Input, InputSize, PasswordInput, ScrollArea,
  SegmentedControl, Switch, Textarea, Tooltip,
};

use crate::theme::{Shade, Type};

pub const ON: &str = "on";

pub fn main(label: &str) -> Button {
  Button::new(label).variant(ButtonVariant::Primary).size(ButtonSize::Md)
}

pub fn quiet(label: &str) -> Button {
  Button::new(label)
    .variant(ButtonVariant::Secondary)
    .size(ButtonSize::Md)
}

pub fn plain(label: &str) -> Button {
  Button::new(label).variant(ButtonVariant::Ghost).size(ButtonSize::Md)
}

/// The label becomes a tooltip only with `.mount(ctx)`.
pub fn icon_button(symbol: &'static str, label: &str) -> Button {
  Button::new(label)
    .variant(ButtonVariant::Ghost)
    .size(ButtonSize::Sm)
    .icon(symbol)
    .icon_only(true)
}

pub fn menu_button(value: &str) -> Button {
  quiet(value).trailing_icon("chevron-down")
}

pub fn switch(label: &str) -> Switch {
  Switch::new(label).label_hidden(true)
}

pub fn segments<T: Clone + PartialEq + Send + Sync + 'static>(
  label: &str,
  value: T,
  choices: impl IntoIterator<Item = (T, &'static str)>,
  on_change: impl Fn(&T) + Send + Sync + 'static,
) -> SegmentedControl<T> {
  SegmentedControl::controlled(value, choices, on_change)
    .label(label)
    .full_width(true)
}

pub fn input(label: &str, text: &Signal<String>) -> Input {
  Input::new(text.clone())
    .label(label)
    .size(InputSize::Lg)
    .full_width(true)
}

pub fn secret(label: &str, text: &Signal<String>) -> PasswordInput {
  PasswordInput::new(text.clone())
    .label(label)
    .size(InputSize::Lg)
    .full_width(true)
}

pub fn growing(label: &str, text: &Signal<String>, most: usize) -> Textarea {
  Textarea::new(text.clone()).label(label).rows(1, most).full_width(true)
}

pub fn field(label: &str, control: impl FieldControl + 'static) -> Field {
  Field::new(label, control).full_width(true)
}

pub fn tip(text: &str) -> Tooltip {
  Tooltip::new(text)
}

pub fn symbol(name: &'static str) -> Icon {
  Icon::new(name).size(IconSize::Md).color(Shade::Soft)
}

pub fn spinner() -> Icon {
  Icon::new("loader-circle")
    .size(IconSize::Sm)
    .color(Shade::Soft)
    .spin(true)
}

/// It is drawn inside, for lists cut what stands over their edge.
pub fn focus() -> Outline {
  Outline::new(2.0, Shade::Focus).offset(-2.0)
}

/// It scrolls once it has a height, such as `.height(Length::Fill)`. Without one it is as high as its content.
/// Only with a `.label(..)` does Tab stop at it and the keys scroll it, which it needs unless Tab goes through what it holds.
pub fn scroll(content: impl Into<Element>) -> ScrollArea {
  ScrollArea::new().child(content)
}

#[derive(Clone)]
pub struct Rename {
  pub id: Arc<str>,
  pub label: Arc<str>,
  pub name: Arc<str>,
  pub width: f32,
  pub refused: Option<Arc<str>>,
  /// Made once, in `create`: a new one in each `render` would render the field each time.
  pub save: Arc<dyn Fn(String) + Send + Sync>,
  pub cancel: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for Rename {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.label, &self.name, &self.refused) == (&other.id, &other.label, &other.name, &other.refused)
      && self.width == other.width
      && Arc::ptr_eq(&self.save, &other.save)
      && Arc::ptr_eq(&self.cancel, &other.cancel)
  }
}

impl From<Rename> for Element {
  fn from(rename: Rename) -> Self {
    Element::component_keyed::<RenameField>(rename.id.clone(), rename)
  }
}

struct RenameField {
  text: Signal<String>,
  left: Arc<Mutex<Left>>,
}

/// A field that goes loses the focus, and must not save once more then.
#[derive(Default)]
struct Left {
  is_over: bool,
  saved: Option<String>,
}

impl Component for RenameField {
  type Props = Rename;

  fn create(ctx: &mut Ctx) -> Self {
    let name = ctx.props::<Rename>().name.to_string();
    Self {
      text: Signal::new(name),
      left: Arc::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let rename = ctx.props::<Rename>().clone();
    let cancel = {
      let (left, cancel) = (self.left.clone(), rename.cancel.clone());
      move || {
        left.lock().unwrap_or_else(PoisonError::into_inner).is_over = true;
        cancel();
      }
    };
    let save = {
      let (rename, left, cancel) = (rename.clone(), self.left.clone(), cancel.clone());
      move |name: &str, is_left: bool| {
        let name = name.trim();
        let mut done = left.lock().unwrap_or_else(PoisonError::into_inner);
        if done.is_over || is_left && done.saved.as_deref() == Some(name) {
          return;
        }
        if name.is_empty() || name == &*rename.name {
          drop(done);
          cancel();
        } else {
          done.saved = Some(name.to_owned());
          drop(done);
          (rename.save)(name.to_owned());
        }
      }
    };
    let enter = {
      let save = save.clone();
      move |name: &str| save(name, false)
    };
    let field = Input::new(self.text.clone())
      .label(&rename.label)
      .size(InputSize::Sm)
      .invalid(rename.refused.is_some())
      .full_width(true)
      .on_submit(enter)
      .on_blur(move |name: &str| save(name, true))
      .id(rename.id.clone());
    Column::new()
      .width(rename.width)
      .on_key_down(move |event: KeyboardEvent| {
        if event.key == "Escape" && event.focus_within {
          event.stop_propagation();
          event.prevent_default();
          cancel();
        }
      })
      .child(field)
      .with_children(
        rename
          .refused
          .map(|why| Text::new(&why).variant(Type::Label.wrapped()).color(Shade::Attention)),
      )
  }
}
