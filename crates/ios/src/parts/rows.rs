use lurq::components::{Button, Column, Row};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use simpleharness_ui::theme::{Radius, Shade};

use super::ALL;
use crate::look::{GROUP, MARGIN, PRESSED, ROW, Size, WHITE, line, symbol, wrapped};

pub const INSET: f32 = 48.0;
const SWITCH: (f32, f32) = (64.0, 28.0);
const THUMB: (f32, f32) = (38.0, 24.0);

pub fn group(ground: Shade, rows: impl IntoIterator<Item = Element>) -> Element {
  Column::new()
    .width(ALL)
    .rounded(GROUP)
    .background(ground)
    .clip()
    .with_children(rows)
    .into()
}

pub fn head(says: &str) -> Element {
  Row::new()
    .width(ALL)
    .padding_horizontal(MARGIN)
    .padding_top(12.0)
    .padding_bottom(2.0)
    .child(line(says, Size::Title3, Shade::Text))
    .into()
}

pub fn foot(says: &str) -> Element {
  Row::new()
    .width(ALL)
    .padding_horizontal(MARGIN)
    .padding_bottom(14.0)
    .child(wrapped(says, Size::Footnote, Shade::Soft).flex(1.0))
    .into()
}

pub struct ListRow<'a> {
  pub id: &'a str,
  pub symbol: &'static str,
  pub says: &'a str,
  pub value: Option<&'a str>,
  pub ends_with: Option<&'static str>,
  pub shade: Shade,
}

impl ListRow<'_> {
  fn begins(&self) -> Button {
    Button::empty()
      .id(self.id)
      .width(ALL)
      .height(ROW)
      .padding_horizontal(MARGIN)
      .spacing(12.0)
      .align_items(Alignment::Center)
      .active(|style| style.opacity(PRESSED))
      .child(symbol(self.symbol).size(20.0).color(self.shade))
      .child(line(self.says, Size::Body, self.shade).max_lines(1))
      .child(Row::new().flex(1.0))
  }

  pub fn row(self, on_click: impl Fn() + Send + Sync + 'static) -> Element {
    let value = self
      .value
      .map(|value| line(value, Size::Body, Shade::Soft).max_lines(1));
    let mark = self
      .ends_with
      .map(|mark| Element::from(symbol(mark).size(16.0).color(Shade::Soft)));
    self
      .begins()
      .with_children(value)
      .with_children(mark)
      .on_click(move |_| on_click())
      .into()
  }

  pub fn switch(self, is_on: bool, on_click: impl Fn() + Send + Sync + 'static) -> Element {
    let thumb = Row::new()
      .size(THUMB.0, THUMB.1)
      .rounded(Radius::Full)
      .background(WHITE);
    let switch = Row::new()
      .size(SWITCH.0, SWITCH.1)
      .padding_horizontal(2.0)
      .rounded(Radius::Full)
      .align_items(Alignment::Center)
      .justify(if is_on { Justify::End } else { Justify::Start })
      .background(if is_on { Shade::Added } else { Shade::Edge })
      .child(thumb);
    self.begins().child(switch).on_click(move |_| on_click()).into()
  }
}
