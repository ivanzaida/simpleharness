use std::sync::Arc;

use lurq::app::theme::IconSize;
use lurq::components::{Button, Column, Row, Text};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::node::{CursorIcon, Element};

use crate::bar::Bar;
use crate::controls::{focus, symbol};
use crate::motion::{turned, unfolds};
use crate::presses::Presses;
use crate::rows::{card, cut, noted};
use crate::theme::{Radius, Shade, Space, Type, height};

/// `rows::card_heading` has no chevron that points down, and keeps a press on the bar for itself.
pub(super) struct Heading<'h> {
  pub id: &'static str,
  pub title: Arc<str>,
  pub of: Option<Arc<str>>,
  pub value: Arc<str>,
  pub is_short: bool,
  pub bar: Option<Bar>,
  pub read_as: Arc<str>,
  pub is_open: &'h Signal<bool>,
}

impl Heading<'_> {
  pub fn over(self, presses: &Presses, rows: impl FnOnce() -> Vec<Element>) -> Column {
    let rows = self.is_open.get().then(|| Column::new().with_children(rows()).into());
    card().child(self.drawn(presses)).child(unfolds("rows", rows))
  }

  fn drawn(self, presses: &Presses) -> Button {
    let (opens, is_open) = (self.is_open.clone(), self.is_open.get());
    let shade = if self.is_short { Shade::Attention } else { Shade::Soft };
    let value = match &self.of {
      Some(_) => noted(&format!("· {}", self.value), Type::Label, shade),
      None => noted(&self.value, Type::Label, shade),
    };
    let says = Row::new()
      .min_width(0.0)
      .flex_shrink(1.0)
      .spacing(Space::Xs)
      .with_children(self.of.map(|of| cut(&of, Type::Label).color(shade)))
      .child(value);
    let values = Row::new()
      .min_width(0.0)
      .flex_shrink(1.0)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .child(says)
      .with_children(self.bar.map(|bar| bar.small().flex_shrink(0.0)));
    Button::empty()
      .id(self.id)
      .describe("a11y_role", "button")
      .describe("a11y_name", self.read_as)
      .describe("a11y_expanded", if is_open { "true" } else { "false" })
      .tab_index(0)
      .focus_visible(|style| style.outline(focus()))
      .hovered(|style| style.background(Shade::Raised2))
      .cursor(CursorIcon::Pointer)
      .height(height::ROW)
      .spacing(Space::Xs)
      .align_items(Alignment::Center)
      .padding_horizontal(Space::Sm)
      .rounded(Radius::Md)
      .on_click(presses.once(self.id, move || opens.set(!is_open)))
      .child(Text::new(&self.title).variant(Type::Label).nowrap().flex_shrink(0.0))
      .child(turned(symbol("chevron-right").size(IconSize::Xs), is_open, true))
      .child(Row::new().flex(1.0))
      .child(values)
  }
}
