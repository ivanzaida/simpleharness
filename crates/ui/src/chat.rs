use lurq::app::ctx::Ctx;
use lurq::app::theme::{IconSize, ShadowStyle};
use lurq::components::{self, Column, Row, Text};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::border::Border;
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element};
use lurq::ui::{Button, ButtonPart, ButtonSize};
use simpleharness_link::changes::Lines;
use simpleharness_link::visible::written_out;

use crate::controls::{focus, icon_button};
use crate::i18n::Words;
use crate::rows::{changed, cut};
use crate::theme::{Radius, Shade, Space, Type, icon};
use crate::words;

const ALL: Dimension = Dimension::Pct(100.0);
const WIDEST: f32 = 480.0;
const BYLINE: f32 = 16.0;
const LINE: f32 = 20.0;

pub fn begins(words: &Words, project: &str) -> Element {
  let project = written_out(project).replace('\n', " ");
  let says = words.t_args("chat.begins", [("project", project)]);
  Row::new()
    .width(ALL)
    .justify(Justify::Center)
    .describe("a11y_role", "heading")
    .describe("a11y_name", says.clone())
    .child(cut(&says, Type::Large))
    .into()
}

pub fn your_message(ctx: &Ctx, text: &str) -> Element {
  let needs = ctx.app_ref().measure_text(text, &Type::Body.style()).width;
  let bubble = Column::new();
  // lurq makes what wraps only as wide as the longest of its lines.
  let bubble = match needs > WIDEST - 2.0 * Space::Md.px() {
    true => bubble.width(WIDEST).max_width(ALL),
    false => bubble.max_width(WIDEST),
  };
  let bubble = bubble
    .flex_shrink(1.0)
    .padding_horizontal(Space::Md)
    .padding_vertical(Space::Sm)
    .rounded(Radius::Xxl)
    .background(Shade::Raised)
    .child(Text::new(text).variant(Type::Body.wrapped()).selectable(true));
  Row::new().width(ALL).justify(Justify::End).child(bubble).into()
}

pub fn byline(agent: &str, model: &str) -> Element {
  let symbol = icon(words::agent_symbol(agent)).size(IconSize::Sm).color(Shade::Soft);
  let model = (!model.is_empty()).then(|| cut(&written_out(model), Type::Label).color(Shade::Soft));
  Row::new()
    .max_width(ALL)
    .height(BYLINE)
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .child(symbol)
    .child(cut(agent, Type::Name))
    .with_children(model)
    .into()
}

pub fn changes_line(
  words: &Words,
  id: &str,
  files: usize,
  lines: Lines,
  on_click: impl Fn() + Send + Sync + 'static,
) -> Element {
  let says = words.t_count("chat.changes", files);
  let line = components::Button::empty()
    .width(ALL)
    .height(LINE)
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .padding_horizontal(Space::Md)
    .rounded(Radius::Sm)
    .foreground(Shade::Soft)
    .hovered(|style| style.foreground(Shade::Text))
    .focus_visible(|style| style.outline(focus()))
    .cursor(CursorIcon::Pointer)
    .tab_index(0)
    .describe("a11y_role", "button")
    .describe("a11y_name", says.clone())
    .on_click(move |_| on_click())
    .child(icon("file-diff").size(IconSize::Sm))
    .child(cut(&says, Type::Label).color(Shade::Text))
    .child(changed(lines))
    .child(icon("chevron-right").size(IconSize::Xs));
  Element::from(line).id(id)
}

/// The label becomes a tooltip only with `.mount(ctx)`.
pub fn to_the_end(words: &Words) -> Button {
  icon_button("arrow-down", &words.t("chat.to_the_end"))
    .size(ButtonSize::Md)
    .style(ButtonPart::Root, |root| {
      root
        .background(Shade::Raised)
        .foreground(Shade::Text)
        .border(Border::inside(1.0, Shade::Edge))
        .radius(Radius::Full)
        .shadow(ShadowStyle::Md)
    })
}
