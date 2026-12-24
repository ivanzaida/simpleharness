use std::sync::Arc;

use lurq::components::Row;
use lurq::node::dimension::Dimension;

use crate::theme::{Radius, Shade, Space};

pub(crate) const SMALL: f32 = 24.0;
const INSIDE: f32 = SMALL - 2.0 * Space::Xxs.px();

pub(crate) struct Bar {
  pub id: String,
  pub of: Arc<str>,
  pub percent: u64,
  pub says: Arc<str>,
  pub is_short: bool,
}

impl Bar {
  pub fn small(&self) -> Row {
    self.drawn(Dimension::Px(filled(self.percent))).width(SMALL)
  }

  pub fn filling_the_room(&self) -> Row {
    let filled = Dimension::Pct(self.percent.min(100) as f32);
    self.drawn(filled).flex(1.0).min_width(SMALL)
  }

  fn drawn(&self, filled: Dimension) -> Row {
    let bar = |height: Space, shade| Row::new().height(height.px()).rounded(Radius::Full).background(shade);
    let shade = if self.is_short { Shade::Attention } else { Shade::Link };
    let fill = (self.percent > 0).then(|| bar(Space::Xs, shade).width(filled).min_width(Space::Xxs.px()));
    bar(Space::Sm, Shade::Edge)
      .padding(Space::Xxs)
      .id(&*self.id)
      .describe("a11y_role", "meter")
      .describe("a11y_name", self.of.clone())
      .describe("a11y_valuemin", "0")
      .describe("a11y_valuemax", "100")
      .describe("a11y_valuenow", self.percent.min(100).to_string())
      .describe("a11y_valuetext", self.says.clone())
      .with_children(fill)
  }
}

fn filled(percent: u64) -> f32 {
  let filled = percent.min(100) as f32 / 100.0 * INSIDE;
  filled.round().max(Space::Xxs.px())
}

#[cfg(test)]
mod tests {
  use super::filled;

  #[test]
  fn bar_is_as_full_as_drawn() {
    for (percent, width) in [
      (1, 2.0),
      (3, 2.0),
      (22, 4.0),
      (34, 7.0),
      (61, 12.0),
      (71, 14.0),
      (92, 18.0),
      (100, 20.0),
      (130, 20.0),
      (u64::MAX, 20.0),
    ] {
      assert_eq!(filled(percent), width, "{percent}");
    }
  }
}
