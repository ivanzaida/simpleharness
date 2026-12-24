use lurq::app::ctx::Ctx;
use lurq::app::theme::IconSize;
use lurq::components::{Column, Row, Text};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::{Justify, ShrinkLimit};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::{Button, ButtonSize, ButtonVariant};
use simpleharness_link::visible::written_out;

use crate::controls::icon_button;
use crate::i18n::Words;
use crate::theme::{Radius, Shade, Space, Type, height, icon};

const ALL: Dimension = Dimension::Pct(100.0);
const RING: f32 = 14.0;
const LEAST: f32 = 96.0;
/// A button can name an account, whose name is as long as a person likes, and the reason still has to be read.
const READABLE: f32 = 240.0;
const LEAST_OF_A_HELP: f32 = 120.0;

/// Of the buttons it decides only how they look.
pub fn failed(ctx: &mut Ctx, why: &str, helps: impl IntoIterator<Item = Button>) -> Element {
  let helps = helps
    .into_iter()
    .map(|help| help.variant(ButtonVariant::Secondary).size(ButtonSize::Sm))
    .map(|help| {
      Row::new()
        .flex_shrink(1.0)
        .shrink_limit(ShrinkLimit::ContentOr(LEAST_OF_A_HELP))
        .child(help.mount(ctx))
    });
  let helps = Row::new()
    .flex_shrink(1.0)
    .shrink_limit(ShrinkLimit::ContentOr(READABLE))
    .shrink_then(2, ShrinkLimit::Content)
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .with_children(helps);
  let why = says(why, Shade::Attention)
    .shrink_order(1)
    .shrink_limit(ShrinkLimit::ContentOr(READABLE))
    .shrink_then(3, ShrinkLimit::MinSize);
  card("alert").child(why).child(helps).into()
}

pub fn working(what: &str) -> Element {
  let ring = icon("loader-circle").size(IconSize::Sm).color(Shade::Text).spin(true);
  let ring = Row::new()
    .size(RING, height::ROW)
    .align_items(Alignment::Center)
    .justify(Justify::Center)
    .child(ring);
  card("status").child(ring).child(says(what, Shade::Text)).into()
}

pub fn stopped(ctx: &mut Ctx, what: &str, helps: impl IntoIterator<Item = Button>) -> Element {
  let helps = helps
    .into_iter()
    .map(|help| help.variant(ButtonVariant::Ghost).size(ButtonSize::Sm).mount(ctx));
  Row::new()
    .max_width(ALL)
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .describe("a11y_role", "status")
    .child(
      Text::new(what)
        .variant(Type::Label.wrapped())
        .color(Shade::Soft)
        .flex_shrink(1.0),
    )
    .with_children(helps)
    .into()
}

pub fn refused(ctx: &mut Ctx, id: &str, why: &str, on_close: impl Fn() + Send + Sync + 'static) -> Element {
  let close = icon_button("x", &Words::of(ctx).t("common.close"))
    .id(id)
    .on_click(move |_| on_close());
  card("alert")
    .child(says(why, Shade::Attention))
    .child(close.mount(ctx))
    .into()
}

fn card(role: &'static str) -> Row {
  Row::new()
    .width(ALL)
    .spacing(Space::Sm)
    .align_items(Alignment::Start)
    .padding(Space::Sm)
    .padding_left(Space::Md)
    .rounded(Radius::Xl)
    .background(Shade::Raised)
    .border_inside(1.0, Shade::Line)
    .describe("a11y_role", role)
}

fn says(text: &str, shade: Shade) -> Column {
  Column::new()
    .flex_full(1.0, 1.0, None)
    .min_width(LEAST)
    .padding_vertical(Space::Xs)
    .child(
      Text::new(&written_out(text))
        .variant(Type::Label.wrapped())
        .color(shade)
        .selectable(true),
    )
}
