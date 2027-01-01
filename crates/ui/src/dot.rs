use lurq::components::Row;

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

  /// Over the upper right corner of a symbol that begins at this place of the same parent.
  pub(crate) fn over_symbol(self, (x, y): (f32, f32), size: f32) -> Row {
    let shade = match self {
      Self::Needs => Shade::Attention,
      Self::New => Shade::Link,
    };
    Row::new()
      .key("dot")
      .absolute(x + size + OVER_THE_EDGE - SIZE, y - OVER_THE_EDGE, SIZE, SIZE)
      .rounded(Radius::Full)
      .background(shade)
      .pointer_events_none()
  }
}
