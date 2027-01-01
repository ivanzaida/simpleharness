use lurq::components::Row;
use lurq::node::Element;

use crate::theme::{Radius, Shade};

const SIZE: f32 = 7.0;
const OVER_THE_EDGE: f32 = 3.0;

/// The order counts: the more urgent come first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Dot {
  Needs,
  New,
}

impl Dot {
  pub(crate) fn says(self) -> &'static str {
    match self {
      Self::Needs => "rows.needs_you",
      Self::New => "rows.new",
    }
  }

  fn at(self, x: f32, y: f32) -> Row {
    let shade = match self {
      Self::Needs => Shade::Attention,
      Self::New => Shade::Link,
    };
    Row::new()
      .key("dot")
      .absolute(x, y, SIZE, SIZE)
      .rounded(Radius::Full)
      .background(shade)
      .pointer_events_none()
  }
}

pub(crate) fn on_symbol(dot: Option<Dot>, symbol: impl Into<Element>, size: f32) -> Row {
  let dot = dot.map(|dot| dot.at(size + OVER_THE_EDGE - SIZE, -OVER_THE_EDGE));
  Row::new().flex_shrink(0.0).child(symbol).with_children(dot)
}

/// Where it stands on the symbol in the middle of the button.
pub(crate) fn on_button(dot: Option<Dot>, button: impl Into<Element>, (size, symbol): (f32, f32)) -> Row {
  let around = (size - symbol) / 2.0;
  let dot = dot.map(|dot| dot.at(size - around + OVER_THE_EDGE - SIZE, around - OVER_THE_EDGE));
  Row::new().flex_shrink(0.0).child(button).with_children(dot)
}
