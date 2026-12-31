pub mod attach;
pub mod bar;
pub mod buttons;
pub mod card;
pub mod code;
pub mod menu;
pub mod message_box;
pub mod reply;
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
use simpleharness_link::phone::Agent;
use simpleharness_ui::theme::Shade;

use crate::live::Shot;
use crate::look::{glass, is_dark, symbol};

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

pub fn photo(of: &Shot, width: f32, height: f32) -> Picture {
  Picture::from_bytes(of.image.bytes.clone())
    .bare(true)
    .decorative(true)
    .fit(PictureFit::Cover)
    .size_px(width, height)
}

/// `name` is the one of the agent, for the wire knows only two of them.
pub fn agent_mark(ctx: &Ctx, agent: Agent, name: &str, size: f32) -> Element {
  let mark = match agent {
    Agent::Claude => "claude",
    Agent::Codex if is_dark(ctx) => "codex-on-dark",
    Agent::Codex => "codex-on-light",
    Agent::Other if name == "DeepSeek" => "deepseek",
    Agent::Other => return symbol("globe").size(size).color(Shade::Soft).into(),
  };
  symbol(mark).size(size).color(Shade::Text).into()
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
