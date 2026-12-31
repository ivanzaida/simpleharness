use lurq::app::ctx::Ctx;
use lurq::components::{Button, Column, Row};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::layout::text_style::TextAlign;
use lurq::node::Element;
use simpleharness_link::phone::Agent;
use simpleharness_ui::theme::{Radius, Shade};

use super::{ALL, agent_mark, divider};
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

pub fn divided(ground: Shade, left: f32, rows: impl IntoIterator<Item = Element>) -> Element {
  let line = || {
    divider(
      if ground == Shade::Raised2 {
        Shade::Edge
      } else {
        Shade::Line
      },
      left,
      MARGIN,
    )
  };
  let rows = rows
    .into_iter()
    .enumerate()
    .flat_map(|(number, row)| (number > 0).then(line).into_iter().chain([row]));
  group(ground, rows.collect::<Vec<_>>())
}

/// Over a group in a sheet.
pub fn small_head(says: &str) -> Element {
  Row::new()
    .width(ALL)
    .padding_horizontal(MARGIN)
    .padding_top(4.0)
    .child(line(says, Size::Footnote, Shade::Soft))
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
    .child(wrapped(says, Size::Footnote, Shade::Soft).flex(1.0))
    .into()
}

pub struct ListRow<'a> {
  pub id: &'a str,
  pub symbol: Option<&'static str>,
  pub says: &'a str,
  pub value: Option<&'a str>,
  pub ends_with: Option<&'static str>,
  pub shade: Shade,
}

impl ListRow<'_> {
  fn begins(&self) -> Button {
    let of = self.symbol.map(|of| {
      symbol(of).size(20.0).color(match self.shade {
        Shade::Text => Shade::Soft,
        shade => shade,
      })
    });
    self.begins_with(of.map(Into::into))
  }

  fn begins_with(&self, mark: Option<Element>) -> Button {
    Button::empty()
      .id(self.id)
      .width(ALL)
      .height(ROW)
      .padding_horizontal(MARGIN)
      .spacing(12.0)
      .align_items(Alignment::Center)
      .active(|style| style.opacity(PRESSED))
      .with_children(mark)
      .child(line(self.says, Size::Body, self.shade).max_lines(1))
  }

  fn ends(&self, begins: Button, shade: Shade) -> Button {
    // The label is never cut, and what has no room beside it is.
    let value = line(self.value.unwrap_or_default(), Size::Body, shade)
      .max_lines(1)
      .flex(1.0)
      .min_width(0.0)
      .text_align(TextAlign::Right);
    let mark = self.ends_with.map(|mark| {
      let shade = if mark == "check" { Shade::Text } else { Shade::Soft };
      symbol(mark).size(16.0).color(shade)
    });
    begins.child(value).with_children(mark)
  }

  pub fn button(self, value: Shade) -> Button {
    self.ends(self.begins(), value)
  }

  pub fn row(self, on_click: impl Fn() + Send + Sync + 'static) -> Element {
    self.button(Shade::Soft).on_click(move |_| on_click()).into()
  }

  pub fn of_an_agent(
    self,
    ctx: &Ctx,
    (agent, name): (Agent, &str),
    on_click: impl Fn() + Send + Sync + 'static,
  ) -> Element {
    let begins = self.begins_with(Some(agent_mark(ctx, agent, name, 20.0)));
    self.ends(begins, Shade::Soft).on_click(move |_| on_click()).into()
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
    self
      .begins()
      .child(Row::new().flex(1.0))
      .child(switch)
      .on_click(move |_| on_click())
      .into()
  }
}
