use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Row, Stack};
use lurq::node::Element;
use lurq::node::border::BorderRadius;
use lurq::node::color::Color;
use lurq::node::dimension::Dimension;

use super::{Colours, FAINT, theme};
use crate::theme::Radius;

const ALL: Dimension = Dimension::Pct(100.0);
/// A window there is round by 16 at least, and by 26 with a large bar of tools. The frame lies around it.
const ROUND_ON_A_MAC: f32 = 20.0;
const BESIDE: f32 = 1.0;

/// It fills what it stands in, with its lines inside. For one around a window that place is larger than the window.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
  pub agent: Arc<str>,
  pub corners: Corners,
  pub line: Line,
  pub is_faint: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corners {
  Square,
  Window,
  /// Round only at the bottom: above the page stands the rest of the pane.
  Pane,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
  Thin,
  Thick,
}

impl Line {
  pub const fn width_with_contrast(self) -> f32 {
    self.of_the_agent() + 2.0 * BESIDE
  }

  const fn of_the_agent(self) -> f32 {
    match self {
      Self::Thin => 2.0,
      Self::Thick => 4.0,
    }
  }
}

impl Corners {
  fn radius(self) -> BorderRadius {
    let round = Radius::Xl.px();
    match self {
      Self::Square => BorderRadius::all(0.0),
      Self::Window => BorderRadius::all(if cfg!(target_os = "macos") {
        ROUND_ON_A_MAC
      } else {
        round
      }),
      Self::Pane => BorderRadius::new(0.0, 0.0, round, round),
    }
  }
}

impl From<Frame> for Element {
  fn from(frame: Frame) -> Self {
    Element::component::<DrawnFrame>(frame)
  }
}

struct DrawnFrame;

impl Component for DrawnFrame {
  type Props = Frame;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let frame = ctx.props::<Frame>();
    let colours = Colours::of(&frame.agent, theme(ctx));
    lines(frame.corners.radius(), frame.line, colours)
      .opacity(if frame.is_faint { FAINT } else { 1.0 })
      .pointer_events_none()
  }
}

/// The contrast lies under the whole of the line, for between two round lines beside each other one sees what lies below.
pub(super) fn lines(corners: BorderRadius, line: Line, colours: Colours) -> Stack {
  let bordered = |width: f32, color: Color| {
    Row::new()
      .size(ALL, ALL)
      .border_inside(width, color)
      .corner_radius_custom(corners)
  };
  let of_the_agent = bordered(line.of_the_agent(), colours.agent);
  Stack::new()
    .size(ALL, ALL)
    .child(bordered(line.width_with_contrast(), colours.contrast))
    .child(Row::new().size(ALL, ALL).padding(BESIDE).child(of_the_agent))
}
