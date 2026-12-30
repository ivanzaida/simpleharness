use std::sync::Arc;

use lurq::animation::{Animation, Easing};
use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Row, Stack, Svg};
use lurq::layout::StackAlignment;
use lurq::node::Element;
use lurq::node::border::Border;
use lurq::node::color::Color;
use lurq::svg::SvgData;
use lurq::ui::{Length, SPIN, SPIN_PERIOD};
use simpleharness_link::visible::written_out;

use super::{Colours, theme};
use crate::controls::symbol;
use crate::i18n::Words;
use crate::theme::{Radius, Shade};
use crate::words::agent_symbol;

pub(crate) const SIDE: f32 = 20.0;
const LINE: f32 = 1.5;
const SYMBOL: f32 = 11.0;

/// Its line is as wide as `LINE` once it is as large as `SIDE`.
const QUARTER: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20" fill="none" stroke="white" stroke-width="1.5"><path d="M3.459 3.459A9.25 9.25 0 0 1 16.541 3.459"/></svg>"#;

pub(super) fn in_a_ring(
  agent: &str,
  symbol_size: impl Into<Length>,
  side: f32,
  ring: impl IntoIterator<Item = Element>,
) -> Stack {
  Stack::new()
    .size(side, side)
    .stack_align(StackAlignment::Center)
    .with_children(ring)
    .child(symbol(agent_symbol(agent)).size(symbol_size))
}

pub(crate) fn at_work(id: Arc<str>, agent: Arc<str>) -> Element {
  Element::component_keyed::<AtWork>("at-work", Shown { id, agent })
}

#[derive(Clone, PartialEq)]
struct Shown {
  id: Arc<str>,
  agent: Arc<str>,
}

struct AtWork;

impl Component for AtWork {
  type Props = Shown;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (Shown { id, agent }, words) = (ctx.props::<Shown>().clone(), Words::of(ctx));
    let colour = Colours::of(&agent, theme(ctx)).agent;
    let track = Row::new()
      .size(SIDE, SIDE)
      .rounded(Radius::Full)
      .border(Border::inside(LINE, Shade::Edge));
    let ring = [track.into(), quarter(colour, ctx.reduced_motion()).into()];
    in_a_ring(&agent, SYMBOL, SIDE, ring).id(id).describe(
      "a11y_name",
      words.t_args("rows.agent_works", [("agent", written_out(&agent))]),
    )
  }
}

fn quarter(colour: Color, is_still: bool) -> Svg {
  let quarter = Svg::new(SvgData::from_str(QUARTER).with_stroke(colour))
    .width(SIDE)
    .height(SIDE);
  if is_still {
    return quarter;
  }
  let turns = Animation::new(SPIN)
    .duration(SPIN_PERIOD)
    .easing(Easing::Linear)
    .infinite();
  quarter.animation(turns)
}
