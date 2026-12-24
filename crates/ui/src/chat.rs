use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::theme::{IconSize, ShadowStyle};
use lurq::components::{self, Column, Row, Text};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::layout::text_style::TextAlign;
use lurq::node::border::Border;
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element};
use lurq::ui::{Button, ButtonPart, ButtonSize};
use simpleharness_link::changes::Lines;
use simpleharness_link::visible::written_out;

use crate::controls::{focus, icon_button, tip};
use crate::i18n::{Part, Words};
use crate::rows::{changed, cut};
use crate::signals::set;
use crate::theme::{Radius, Shade, Space, Type, icon};
use crate::words;

const ALL: Dimension = Dimension::Pct(100.0);
const WIDEST: f32 = 480.0;
const BYLINE: f32 = 16.0;
const LINE: f32 = 20.0;

pub fn begins(words: &Words, project: &str) -> Element {
  let project = written_out(project).replace('\n', " ");
  Row::new()
    .width(ALL)
    .describe("a11y_role", "heading")
    .describe("a11y_name", words.t_args("chat.begins", [("project", &project)]))
    .child(Element::component::<Question>(Arc::from(project)))
    .into()
}

struct Question {
  room: ElementRef,
  width: Signal<f32>,
}

impl Component for Question {
  type Props = Arc<str>;

  fn create(ctx: &mut Ctx) -> Self {
    let (room, width) = (ElementRef::new(), ctx.signal(0.0));
    room.observe_rect_before_paint({
      let width = width.clone();
      move |room| set(&width, room.width)
    });
    Self { room, width }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let project = ctx.props::<Arc<str>>().clone();
    let words = Words::of(ctx);
    let asks = |project: &str| words.t_args("chat.begins", [("project", project)]);
    let shorter = shorter(ctx, &words, &project, self.width.get());
    let says = Text::new(&asks(shorter.as_deref().unwrap_or(&project)))
      .variant(Type::Large)
      .text_align(TextAlign::Center)
      .min_width(0.0)
      .flex_shrink(1.0);
    let says = match shorter {
      Some(_) => tip(&asks(&project)).mount(ctx, says),
      None => says.into(),
    };
    Row::new()
      .ref_element(self.room.clone())
      .width(ALL)
      .justify(Justify::Center)
      .child(says)
  }
}

/// lurq cuts a text at its end, and there stands the question mark. With this the name has room in the second row.
fn shorter(ctx: &Ctx, words: &Words, project: &str, room: f32) -> Option<String> {
  let style = ctx.theme().typography_style(Type::Large);
  let fits = |text: &str| ctx.app_ref().measure_text(text, &style).width <= room;
  let parts = words.t_parts("chat.begins").into_iter();
  let after: String = parts
    .skip_while(|part| matches!(part, Part::Text(_)))
    .filter_map(|part| match part {
      Part::Text(text) => Some(text),
      Part::Place(_) => None,
    })
    .collect();
  if room == 0.0 || fits(&format!("{project}{after}")) {
    return None;
  }
  let ends: Vec<usize> = project.char_indices().map(|(at, _)| at).collect();
  let many = ends.partition_point(|end| fits(&format!("{}…{after}", &project[..*end])));
  let end = ends.get(many.saturating_sub(1)).copied().unwrap_or_default();
  Some(format!("{}…", project[..end].trim_end()))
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
