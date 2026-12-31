use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::components::{Button, Row};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use simpleharness_ui::theme::{Radius, Shade};

use super::{ALL, on_glass};
use crate::look::{PRESSED, Size, TOUCH, line, symbol};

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

pub fn quiet(id: &str, says: &str, shade: Shade, on_click: impl Fn() + Send + Sync + 'static) -> Element {
  pressed(id, on_click)
    .width(ALL)
    .height(HEIGHT)
    .background(Shade::Raised2)
    .child(line(says, Size::BodyMedium, shade))
    .into()
}

pub fn only_words(id: &str, says: &str, on_click: impl Fn() + Send + Sync + 'static) -> Element {
  pressed(id, on_click)
    .width(ALL)
    .height(TOUCH)
    .child(line(says, Size::Body, Shade::Text))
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
  on_click: impl Fn() + Send + Sync + 'static,
) -> Element {
  pressed(id, on_click)
    .size(TOUCH, TOUCH)
    .name(name)
    .child(symbol(of).size(size).color(Shade::Text))
    .into()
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

pub fn stop(id: &str, name: Arc<str>, on_click: impl Fn() + Send + Sync + 'static) -> Element {
  pressed(id, on_click)
    .size(TOUCH, TOUCH)
    .name(name)
    .background(Shade::Strong)
    .child(Row::new().size(STOP, STOP).rounded(3.0).background(Shade::OnStrong))
    .into()
}
