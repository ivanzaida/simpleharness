use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, Stack};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::{Element, Gradient, GradientStop, HitTestBehavior};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use super::ALL;
use super::buttons::round_glass;
use crate::look::{BAR, MARGIN, Size, TOUCH, short_line};

/// From the top of the bar: above it nothing that scrolls may be read through the title.
const TITLE_ENDS: f32 = 46.0;

/// Over what scrolls, which goes away under it.
pub fn over(ctx: &mut Ctx, ground: Shade, inside: impl Into<Element>) -> Element {
  let top = ctx.safe_area().top;
  let ground = ctx.theme().palette_color(ground);
  let fade = Gradient::linear(
    180.0,
    [
      GradientStop::at(ground, (top + TITLE_ENDS) / (top + BAR)),
      GradientStop::at(ground.with_alpha(0), 1.0),
    ],
  );
  let row = Column::new()
    .width(ALL)
    .height(BAR)
    .padding_horizontal(MARGIN)
    .justify(Justify::Center)
    .overflow_visible()
    .hit_test(HitTestBehavior::ContentOnly)
    .child(inside);
  Column::new()
    .width(ALL)
    .padding_top(top)
    .background_gradient(fade)
    .overflow_visible()
    .hit_test(HitTestBehavior::ContentOnly)
    .child(row)
    .into()
}

pub fn with_title(ctx: &mut Ctx, ground: Shade, title: &str, below: Option<&str>, right: Option<Element>) -> Element {
  let words = Words::of(ctx);
  let navigator = ctx.navigator();
  let back = round_glass(ctx, "back", words.t("talk.back"), "chevron-left", move || {
    if let Some(navigator) = &navigator {
      navigator.back();
    }
  });
  let below = below.map(|below| short_line(below, Size::Footnote, Shade::Soft).max_width(ALL));
  let title = Column::new()
    .flex(1.0)
    .min_width(0.0)
    .spacing(1.0)
    .align_items(Alignment::Center)
    .child(short_line(title, Size::BodyStrong, Shade::Text).max_width(ALL))
    .with_children(below);
  let nothing = || Row::new().size(TOUCH, TOUCH).into();
  let row = Row::new()
    .width(ALL)
    .spacing(12.0)
    .align_items(Alignment::Center)
    .overflow_visible()
    .child(back)
    .child(title)
    .child(right.unwrap_or_else(nothing));
  over(ctx, ground, row)
}

/// `scrolls` fills the screen, `top` lies over its upper edge and `bottom` over its lower one.
pub fn screen(ground: Shade, scrolls: impl Into<Element>, top: Element, bottom: Option<Element>) -> Element {
  let bottom = bottom.map(|bottom| {
    Column::new()
      .size(ALL, ALL)
      .justify(Justify::End)
      .overflow_visible()
      .hit_test(HitTestBehavior::ContentOnly)
      .child(bottom)
  });
  Stack::new()
    .size(ALL, ALL)
    .background(ground)
    .child(scrolls)
    .child(top)
    .with_children(bottom)
    .into()
}
