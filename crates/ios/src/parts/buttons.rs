use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::components::{Button, Row};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use simpleharness_ui::theme::{Radius, Shade};

use super::{ALL, on_glass};
use crate::look::{NOT_NOW, PRESSED, Size, TOUCH, line, symbol};

const HEIGHT: f32 = 50.0;
const STOP: f32 = 14.0;

fn pressed(id: &str, on_click: impl Fn() + Send + Sync + 'static) -> Button {
  Button::empty()
    .id(id)
    .align_items(Alignment::Center)
    .justify(Justify::Center)
    .rounded(Radius::Full)
    .active(|style| style.opacity(PRESSED))
    .on_click(move |_| on_click())
}

pub fn prominent(id: &str, says: &str, on_click: impl Fn() + Send + Sync + 'static) -> Element {
  pressed(id, on_click)
    .width(ALL)
    .height(HEIGHT)
    .background(Shade::Strong)
    .child(line(says, Size::BodyStrong, Shade::OnStrong))
    .into()
}

pub fn prominent_if(may: bool, id: &str, says: &str, on_click: impl Fn() + Send + Sync + 'static) -> Element {
  let button = prominent(id, says, move || {
    if may {
      on_click();
    }
  });
  Row::new()
    .width(ALL)
    .opacity(if may { 1.0 } else { NOT_NOW })
    .child(button)
    .into()
}

/// The one of a card.
pub fn small(id: &str, says: &str, ground: Shade, on_click: impl Fn() + Send + Sync + 'static) -> Element {
  pressed(id, on_click)
    .height(TOUCH)
    .padding_horizontal(16.0)
    .background(ground)
    .child(line(says, Size::SubheadMedium, Shade::Text))
    .into()
}

pub fn quiet(id: &str, says: &str, shade: Shade, on_click: impl Fn() + Send + Sync + 'static) -> Element {
  pressed(id, on_click)
    .width(ALL)
    .height(HEIGHT)
    .background(Shade::Raised2)
    .child(line(says, Size::BodyMedium, shade))
    .into()
}

pub fn round_glass(
  ctx: &Ctx,
  id: &str,
  name: Arc<str>,
  of: &'static str,
  on_click: impl Fn() + Send + Sync + 'static,
) -> Element {
  let button = pressed(id, on_click)
    .size(TOUCH, TOUCH)
    .name(name)
    .child(symbol(of).size(22.0).color(Shade::Text));
  on_glass(ctx, button)
}

pub fn round_plain(
  id: &str,
  name: Arc<str>,
  of: &'static str,
  size: f32,
  shade: Shade,
  on_click: impl Fn() + Send + Sync + 'static,
) -> Button {
  pressed(id, on_click)
    .size(TOUCH, TOUCH)
    .name(name)
    .child(symbol(of).size(size).color(shade))
}

pub fn round_strong(
  id: &str,
  name: Arc<str>,
  of: &'static str,
  side: f32,
  on_click: impl Fn() + Send + Sync + 'static,
) -> Element {
  pressed(id, on_click)
    .size(side, side)
    .name(name)
    .background(Shade::Strong)
    .child(symbol(of).size(20.0).color(Shade::OnStrong))
    .into()
}

/// A dark one stands beside a "Send" that is the white button then.
pub fn stop(name: Arc<str>, is_strong: bool, on_click: impl Fn() + Send + Sync + 'static) -> Element {
  let (ground, square) = match is_strong {
    true => (Shade::Strong, Shade::OnStrong),
    false => (Shade::Raised, Shade::Text),
  };
  pressed("stop", on_click)
    .size(TOUCH, TOUCH)
    .name(name)
    .background(ground)
    .child(Row::new().size(STOP, STOP).rounded(3.0).background(square))
    .into()
}
