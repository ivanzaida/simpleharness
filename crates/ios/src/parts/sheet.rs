use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::app::events::HistoryEvent;
use lurq::components::{Column, Row, Sheet, SheetDetent, SheetProps, SheetStyle};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use super::ALL;
use super::buttons::round_glass;
use crate::look::{BAR, MARGIN, SHEET, Size, TOUCH, short_line};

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

pub struct Inside {
  pub title: Arc<str>,
  /// In place of the X, on a page behind the first.
  pub back: Option<Box<dyn Fn() + Send + Sync>>,
  pub parts: Vec<Element>,
  /// It stands at the bottom, however high the sheet is.
  pub last: Element,
}

/// `is_large` is as high as a sheet can be. Another is as high as what is in it.
pub fn sheet(
  ctx: &mut Ctx,
  open: Signal<bool>,
  is_large: bool,
  inside: impl Fn(&mut Ctx) -> Inside + Send + Sync + 'static,
) -> Element {
  sheet_with(ctx, open, is_large, || {}, inside)
}

pub fn sheet_with(
  ctx: &mut Ctx,
  open: Signal<bool>,
  is_large: bool,
  on_dismiss: impl Fn() + Send + Sync + 'static,
  inside: impl Fn(&mut Ctx) -> Inside + Send + Sync + 'static,
) -> Element {
  let detent = if is_large {
    SheetDetent::Large
  } else {
    SheetDetent::Content
  };
  let props = SheetProps::new(open.clone())
    .detents([detent])
    .style(style(ctx))
    .on_dismiss(on_dismiss);
  Sheet::mount_with(ctx, props, move |ctx| {
    let Inside {
      title,
      back,
      parts,
      last,
    } = inside(ctx);
    let content = Column::new()
      .width(ALL)
      .flex(if is_large { 1.0 } else { 0.0 })
      .min_height(0.0)
      .padding_horizontal(MARGIN)
      .padding_bottom(UNDER)
      .spacing(12.0)
      .with_children(parts)
      .child(last);
    let whole = Column::new()
      .width(ALL)
      .padding_top(OVER_THE_HEAD)
      .spacing(16.0)
      .overflow_visible()
      // Whoever hears it takes it, so the screen below is not swiped away.
      .on_history_back(|_: HistoryEvent| {})
      .child(head(ctx, &title, back, open.clone()))
      .child(content);
    match is_large {
      true => whole.height(ALL).into(),
      false => whole.into(),
    }
  })
}

/// How high the middle of a sheet can be before it scrolls. `around` is what else is in the window.
pub fn most(ctx: &Ctx, around: f32) -> f32 {
  let window = ctx.window();
  (window.logical_height() - window.safe_area.keyboard - around).max(TOUCH)
}

fn head(ctx: &mut Ctx, title: &str, back: Option<Box<dyn Fn() + Send + Sync>>, open: Signal<bool>) -> Element {
  let words = Words::of(ctx);
  let leads = match back {
    Some(back) => round_glass(ctx, "sheet-back", words.t("talk.back"), "chevron-left", back),
    None => round_glass(ctx, "sheet-close", words.t("sheets.close"), "x", move || {
      open.set(false)
    }),
  };
  let title = Row::new()
    .flex(1.0)
    .min_width(0.0)
    .justify(Justify::Center)
    .child(short_line(title, Size::BodyStrong, Shade::Text).max_width(ALL));
  Row::new()
    .width(ALL)
    .height(TOUCH)
    .max_height(BAR)
    .padding_horizontal(MARGIN)
    .align_items(Alignment::Center)
    .overflow_visible()
    .child(leads)
    .child(title)
    .child(Row::new().size(TOUCH, TOUCH))
    .into()
}
