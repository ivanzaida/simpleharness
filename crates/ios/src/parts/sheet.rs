use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, Sheet, SheetDetent, SheetProps, SheetStyle};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use super::ALL;
use super::buttons::round_glass;
use crate::look::{BAR, MARGIN, SHEET, Size, TOUCH, line};

const OVER_THE_HEAD: f32 = 17.0;
/// Over the room of the home indicator, which the sheet keeps clear itself.
const UNDER: f32 = 16.0;

fn style(ctx: &Ctx) -> SheetStyle {
  let theme = ctx.theme();
  SheetStyle {
    backdrop: theme.palette_color(Shade::Scrim),
    dim: 1.0,
    grabber_color: theme.palette_color(Shade::Edge),
    grabber_top: 6.0,
    top_margin: 12.0,
    ..SheetStyle::new()
  }
  .background(theme.palette_color(Shade::Raised))
  .corner_radius(SHEET)
  .glass(None)
  .grabber(true)
}

/// Its last part stands at the bottom, however high the sheet is.
pub fn sheet(
  ctx: &mut Ctx,
  open: Signal<bool>,
  is_large: bool,
  title: impl Fn(&mut Ctx) -> Arc<str> + Send + Sync + 'static,
  content: impl Fn(&mut Ctx) -> (Vec<Element>, Element) + Send + Sync + 'static,
) -> Element {
  let detent = if is_large {
    SheetDetent::Large
  } else {
    SheetDetent::Content
  };
  let props = SheetProps::new(open.clone()).detents([detent]).style(style(ctx));
  Sheet::mount_with(ctx, props, move |ctx| {
    let title = title(ctx);
    let (parts, last) = content(ctx);
    let inside = Column::new()
      .width(ALL)
      .flex(if is_large { 1.0 } else { 0.0 })
      .padding_horizontal(MARGIN)
      .padding_bottom(UNDER)
      .spacing(12.0)
      .with_children(parts)
      .child(Row::new().flex(1.0))
      .child(last);
    let whole = Column::new()
      .width(ALL)
      .padding_top(OVER_THE_HEAD)
      .spacing(16.0)
      .overflow_visible()
      .child(head(ctx, &title, open.clone()))
      .child(inside);
    match is_large {
      true => whole.height(ALL).into(),
      false => whole.into(),
    }
  })
}

fn head(ctx: &mut Ctx, title: &str, open: Signal<bool>) -> Element {
  let name: Arc<str> = Words::of(ctx).t("sheets.close");
  let close = round_glass(ctx, "sheet-close", name, "x", move || open.set(false));
  let title = Row::new()
    .flex(1.0)
    .justify(Justify::Center)
    .child(line(title, Size::BodyStrong, Shade::Text).max_lines(1));
  Row::new()
    .width(ALL)
    .height(TOUCH)
    .max_height(BAR)
    .padding_horizontal(MARGIN)
    .align_items(Alignment::Center)
    .overflow_visible()
    .child(close)
    .child(title)
    .child(Row::new().size(TOUCH, TOUCH))
    .into()
}
