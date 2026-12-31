pub mod attach;
pub mod bar;
pub mod buttons;
pub mod card;
pub mod code;
pub mod dictate;
pub mod menu;
pub mod message_box;
pub mod rows;
pub mod sheet;
pub mod steps;
pub mod talk;
pub mod waiting;

use lurq::app::ctx::Ctx;
use lurq::app::theme::TypographyStyle;
use lurq::components::{Button, Column, Row, TextInput};
use lurq::core::Signal;
use lurq::layout::glass::Glass;
use lurq::layout::text_style::TextStyle;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::{Picture, PictureFit};
use simpleharness_ui::theme::Shade;

use crate::look::{glass, is_dark, symbol};
use crate::made_up::Photo;

pub const ALL: Dimension = Dimension::Pct(100.0);

pub trait OnGlass: Into<Element> {
  fn of_glass(self, glass: Glass) -> Self;
  fn on_ground(self) -> Self;
}

macro_rules! on_glass {
  ($($component:ty),*) => {$(
    impl OnGlass for $component {
      fn of_glass(self, glass: Glass) -> Self {
        self.glass(glass)
      }

      fn on_ground(self) -> Self {
        self.background(Shade::Raised2)
      }
    }
  )*};
}

on_glass!(Button, Column, Row);

pub fn on_glass(ctx: &Ctx, on: impl OnGlass) -> Element {
  match glass(ctx) {
    Some(glass) => on.of_glass(glass).into(),
    None => on.on_ground().into(),
  }
}

/// `size` is one of `look::Size`, or that wrapped.
pub fn field(ctx: &Ctx, id: &str, text: Signal<String>, hint: &str, size: impl Into<TypographyStyle>) -> TextInput {
  let theme = ctx.theme();
  let style = theme.typography_style(size);
  let hint_style = TextStyle {
    color: theme.palette_color(Shade::Soft),
    ..style.clone()
  };
  TextInput::new(text)
    .text_style(style)
    .placeholder_style(hint_style)
    .placeholder(hint)
    .foreground(Shade::Text)
    .caret_color(Shade::Link)
    .id(id)
}

pub fn photo(of: Photo, width: f32, height: f32) -> Picture {
  let bytes: &'static [u8] = match of {
    Photo::Printed => include_bytes!("../../made_up/printed.jpg"),
    Photo::Page => include_bytes!("../../made_up/page.jpg"),
  };
  Picture::from_bytes(bytes)
    .bare(true)
    .decorative(true)
    .fit(PictureFit::Cover)
    .size_px(width, height)
}

/// Wide and high, in points.
pub fn size_of(of: Photo) -> (f32, f32) {
  match of {
    Photo::Printed => (804.0, 1072.0),
    Photo::Page => (696.0, 1000.0),
  }
}

pub fn agent_mark(ctx: &Ctx, agent: &str, size: f32) -> Element {
  let name = match agent {
    "claude" => "claude",
    "deepseek" => "deepseek",
    "codex" if is_dark(ctx) => "codex-on-dark",
    "codex" => "codex-on-light",
    _ => return symbol("globe").size(size).color(Shade::Soft).into(),
  };
  symbol(name).size(size).color(Shade::Text).into()
}

pub fn divider(shade: Shade, left: f32, right: f32) -> Element {
  let line = Column::new().width(ALL).height(1.0).background(shade);
  Column::new()
    .width(ALL)
    .padding_left(left)
    .padding_right(right)
    .child(line)
    .into()
}
