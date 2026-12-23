use lurq::app::theme::IconSize;
use lurq::components::{self, Column, Row, Text};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element};
use lurq::ui::Icon;
use simpleharness_link::visible::written_out;

use crate::controls::focus;
use crate::theme::{Radius, Shade, Space, Type, height};
use crate::words;

const ALL: Dimension = Dimension::Pct(100.0);
const MARK: (f32, f32) = (14.0, 20.0);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanStep {
  pub words: String,
  pub state: PlanState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanState {
  Done,
  AtWork,
  ToCome,
  StoppedHere,
}

pub fn step(step: &PlanStep) -> Element {
  let (symbol, shade, of, says) = match step.state {
    PlanState::Done => ("check", Shade::Soft, Type::Label, "Done"),
    PlanState::AtWork => ("loader-circle", Shade::Text, Type::Name, "At work"),
    PlanState::ToCome => ("circle", Shade::Soft, Type::Label, "To come"),
    PlanState::StoppedHere => ("circle-dashed", Shade::Text, Type::Label, "Stopped here"),
  };
  let mark = Icon::new(symbol)
    .size(IconSize::Sm)
    .spin(step.state == PlanState::AtWork);
  let mark = Row::new()
    .size(MARK.0, MARK.1)
    .align_items(Alignment::Center)
    .justify(Justify::Center)
    .describe("a11y_name", says)
    .child(mark);
  let words = Text::new(&written_out(&step.words)).variant(of.wrapped());
  Row::new()
    .width(ALL)
    .spacing(Space::Sm)
    .align_items(Alignment::Start)
    .padding_vertical(Space::Xxs)
    .foreground(shade)
    .describe("a11y_role", "listitem")
    .child(mark)
    .child(Column::new().flex(1.0).min_width(0.0).child(words))
    .into()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fold {
  Earlier { hidden: usize },
  More { hidden: usize },
  Less,
}

pub fn fold(id: &str, fold: Fold, on_click: impl Fn() + Send + Sync + 'static) -> Element {
  let (symbol, name, hidden) = match fold {
    Fold::Earlier { hidden } => ("chevron-up", "Show earlier", Some(hidden)),
    Fold::More { hidden } => ("chevron-down", "Show more", Some(hidden)),
    Fold::Less => ("chevron-up", "Show less", None),
  };
  let label = |says: &str| Text::new(says).variant(Type::Label).nowrap();
  let row = components::Button::empty()
    .height(height::ROW)
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .padding_right(Space::Xs)
    .rounded(Radius::Sm)
    .foreground(Shade::Soft)
    .hovered(|style| style.foreground(Shade::Text))
    .focus_visible(|style| style.outline(focus()))
    .cursor(CursorIcon::Pointer)
    .tab_index(0)
    .describe("a11y_role", "button")
    .describe("a11y_name", name)
    .on_click(move |_| on_click())
    .child(Icon::new(symbol).size(IconSize::Sm))
    .child(label(name))
    .with_children(hidden.map(|hidden| label(&format!("· {}", words::grouped(hidden)))));
  Element::from(row).id(id)
}
