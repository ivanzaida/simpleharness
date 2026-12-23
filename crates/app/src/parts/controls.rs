//! What one presses and writes into: the group `Controls`.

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

/// The state of a button whose thing is open or on: `icon_button(..).state(ON, is_open)`.
pub const ON: &str = "on";

/// The one button that does the main thing. All buttons are as high as a line; `.size(ButtonSize::Sm)` makes one that fits
/// into a row. While it does its work it is `.loading(true)` and cannot be pressed.
pub fn main(label: &str) -> Button {
  Button::new(label).variant(ButtonVariant::Primary).size(ButtonSize::Md)
}

/// Any other button.
pub fn quiet(label: &str) -> Button {
  Button::new(label)
    .variant(ButtonVariant::Secondary)
    .size(ButtonSize::Md)
}

/// One that stands back beside another: "Deny", "Skip".
pub fn plain(label: &str) -> Button {
  Button::new(label).variant(ButtonVariant::Ghost).size(ButtonSize::Md)
}

/// A symbol alone. Its label is what a tooltip says, and whoever cannot see it hears; the tooltip comes with `.mount(ctx)`.
pub fn icon_button(symbol: &'static str, label: &str) -> Button {
  Button::new(label)
    .variant(ButtonVariant::Ghost)
    .size(ButtonSize::Sm)
    .icon(symbol)
    .icon_only(true)
}

/// A button that shows what is chosen and opens the menu to choose something else.
pub fn menu_button(value: &str) -> Button {
  quiet(value).trailing_icon("chevron-down")
}

/// On or off. The name of what it switches stands beside it already, so here it is only for whoever cannot see it.
pub fn switch(label: &str) -> Switch {
  Switch::new(label).label_hidden(true)
}

/// One of a few, all of them in view.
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

/// A line to write in. What is written is in `text`.
pub fn input(label: &str, text: &Signal<String>) -> Input {
  Input::new(text.clone())
    .label(label)
    .size(InputSize::Lg)
    .full_width(true)
}

/// The same for a key: it is hidden, unless the person wants to see what they type.
pub fn secret(label: &str, text: &Signal<String>) -> PasswordInput {
  PasswordInput::new(text.clone())
    .label(label)
    .size(InputSize::Lg)
    .full_width(true)
}

/// A text that grows from one line to so many, and then scrolls.
pub fn growing(label: &str, text: &Signal<String>, most: usize) -> Textarea {
  Textarea::new(text.clone()).label(label).rows(1, most).full_width(true)
}

/// A control with its name above it, and below it a note (`.description(..)`) or what is wrong with it (`.error(..)`).
pub fn field(label: &str, control: impl FieldControl + 'static) -> Field {
  Field::new(label, control).full_width(true)
}

/// What is said while the pointer rests on something: `tip("..").mount(ctx, element)`.
pub fn tip(text: &str) -> Tooltip {
  Tooltip::new(text)
}

/// A symbol as it stands beside a text: quiet, 16 wide.
pub fn symbol(name: &'static str) -> Icon {
  Icon::new(name).size(IconSize::Md).color(Shade::Soft)
}

/// It turns while something is at work.
pub fn spinner() -> Icon {
  Icon::new("loader-circle")
    .size(IconSize::Sm)
    .color(Shade::Soft)
    .spin(true)
}

/// The line around what has the focus of the keyboard, for what is no control of lurq: `.focus_visible(|style|
/// style.outline(focus()))`. It is drawn inside, for lists cut what stands over their edge.
pub fn focus() -> Outline {
  Outline::new(2.0, Shade::Focus).offset(-2.0)
}

/// Whatever can be longer than its room.
pub fn scroll(content: impl Into<Element>) -> ScrollArea {
  ScrollArea::new().child(content)
}

/// The field in which a name is changed where it stands. All of the name is chosen at first. Enter and leaving the field
/// save it, Esc does not. If it is refused, the field stays and says why.
#[derive(Clone)]
pub struct Rename {
  pub id: Arc<str>,
  /// What gets another name, for whoever cannot see it.
  pub label: Arc<str>,
  pub name: Arc<str>,
  pub width: f32,
  /// Why the last one was not taken.
  pub refused: Option<Arc<str>>,
  /// Made once, in `create`. It is not called with the name as it was; that is a `cancel`.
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

/// What was done with the name so far. A field that goes loses the focus, and must not save once more then.
#[derive(Default)]
struct Left {
  /// The person has given it up, or left it as it was.
  is_over: bool,
  /// The name that was handed on last.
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
    // Leaving the field saves a name that Enter has not saved already.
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
