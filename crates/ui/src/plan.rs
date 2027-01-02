use std::sync::Arc;

use lurq::app::theme::IconSize;
use lurq::components::{self, Column, Row, Text};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element};
use simpleharness_link::visible::written_out;

use crate::controls::focus;
use crate::i18n::Words;
use crate::motion::{self, room_above, room_beside, unfolds};
use crate::step::{self, Opens, State, Word};
use crate::theme::{Radius, Shade, Space, Type, height, icon};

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
  /// At work when its computer was last reached.
  LastSeen,
  ToCome,
  StoppedHere,
}

pub struct Plan {
  pub id: Arc<str>,
  pub headline: Option<String>,
  pub done: usize,
  pub all: usize,
  /// `None` while it is folded.
  pub steps: Option<Vec<Element>>,
  /// Is made once, in `create`, as that of a step.
  pub on_press: Arc<dyn Fn() + Send + Sync>,
  pub moves: bool,
}

pub fn plan(words: &Words, plan: Plan) -> Element {
  let count = [("done", words.number(plan.done)), ("all", words.number(plan.all))];
  let (block, is_open) = (format!("{}-block", plan.id), plan.steps.is_some());
  let (did, about) = match plan.headline {
    Some(headline) => (Arc::default(), vec![Word::Name(headline)]),
    None => (words.t("plan.plan"), Vec::new()),
  };
  let head = step::step(plan.id, State::Done { after: None }, &did)
    .about(about)
    .result(Some(words.t_args("plan.count", count).to_string()))
    .opens(Opens::Below { is_open }, plan.on_press)
    .moves(plan.moves);
  let around = if is_open { Space::Lg.px() } else { 0.0 };
  let head = Row::new()
    .width(ALL)
    .overflow_visible()
    .child(room_beside("before", around).moves(plan.moves))
    .child(Column::new().flex(1.0).min_width(0.0).overflow_visible().child(head))
    .child(room_beside("behind", around).moves(plan.moves));
  // As wide from the first frame on as in the end, or their words would wrap anew on the way.
  let steps = plan.steps.map(|steps| {
    let steps = Column::new()
      .width(ALL)
      .padding_horizontal(Space::Lg)
      .describe("a11y_role", "list")
      .with_children(steps);
    steps.into()
  });
  // The head keeps its place in the tree, and so the focus, whether there is a frame or not.
  let column = Column::new()
    .width(ALL)
    .overflow_visible()
    .rounded(Radius::Xl)
    .child(room_above("above", around).moves(plan.moves))
    .child(head)
    .child(unfolds("steps", steps).above(Space::Sm.px()).moves(plan.moves))
    .child(room_above("below", around).moves(plan.moves));
  let column = motion::frame_comes(column, plan.moves);
  let column = match is_open {
    true => column.border_inside(1.0, Shade::Line),
    false => column,
  };
  column.id(block).into()
}

pub fn step(words: &Words, step: &PlanStep) -> Element {
  let (symbol, shade, of, says) = match step.state {
    PlanState::Done => ("check", Shade::Soft, Type::Label, "plan.done"),
    PlanState::AtWork => ("loader-circle", Shade::Text, Type::Name, "plan.at_work"),
    PlanState::LastSeen => ("loader-circle", Shade::Text, Type::Label, "plan.at_work"),
    PlanState::ToCome => ("circle-dashed", Shade::Soft, Type::Label, "plan.to_come"),
    PlanState::StoppedHere => ("circle-pause", Shade::Text, Type::Label, "plan.stopped_here"),
  };
  let mark = icon(symbol).size(IconSize::Sm).spin(step.state == PlanState::AtWork);
  let mark = Row::new()
    .size(MARK.0, MARK.1)
    .align_items(Alignment::Center)
    .justify(Justify::Center)
    .describe("a11y_name", words.t(says))
    .child(mark);
  let step = Text::new(&written_out(&step.words)).variant(of.wrapped());
  Row::new()
    .width(ALL)
    .spacing(Space::Sm)
    .align_items(Alignment::Start)
    .padding_vertical(Space::Xxs)
    .foreground(shade)
    .describe("a11y_role", "listitem")
    .child(mark)
    .child(Column::new().flex(1.0).min_width(0.0).child(step))
    .into()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fold {
  Earlier { hidden: usize },
  More { hidden: usize },
  Less,
}

pub fn fold(words: &Words, id: &str, fold: Fold, on_click: impl Fn() + Send + Sync + 'static) -> Element {
  let (symbol, name, hidden) = match fold {
    Fold::Earlier { hidden } => ("chevron-up", words.t("plan.show_earlier"), Some(hidden)),
    Fold::More { hidden } => ("chevron-down", words.t("common.show_more"), Some(hidden)),
    Fold::Less => ("chevron-up", words.t("common.show_less"), None),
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
    .describe("a11y_name", name.clone())
    .on_click(move |_| on_click())
    .child(icon(symbol).size(IconSize::Sm))
    .child(label(&name))
    .with_children(hidden.map(|hidden| label(&format!("· {}", words.number(hidden)))));
  Element::from(row).id(id)
}
