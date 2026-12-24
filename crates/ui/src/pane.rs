mod heading;
mod item;
mod list;
mod whole;

use lurq::components::{Column, Row, Text};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::node::border::Border;
use lurq::node::dimension::Dimension;

pub use self::heading::{Heading, Pin, Press};
pub use self::item::{File, Helper, Item, Task};
pub(crate) use self::item::{Room, from_the_left, in_one_line};
pub(crate) use self::list::Listed;
pub use self::list::{List, Picked};
pub(crate) use self::whole::whole;
use crate::theme::{Radius, Shade, Space, Type};

const ALL: Dimension = Dimension::Pct(100.0);

/// Six rows and "Show more" have room in it from a window of 600 on.
const MOST: Dimension = Dimension::Pct(55.0);

/// It fills the room that it is given, which has to have a height.
pub fn pane(heading: Heading) -> Pane {
  Pane {
    heading,
    list: None,
    below: None,
  }
}

#[must_use = "it is an element once it is put into one"]
pub struct Pane {
  heading: Heading,
  list: Option<Element>,
  below: Option<Element>,
}

impl Pane {
  pub fn list(mut self, list: impl Into<Element>) -> Self {
    self.list = Some(list.into());
    self
  }

  /// It has to scroll by itself.
  pub fn below(mut self, below: impl Into<Element>) -> Self {
    self.below = Some(below.into());
    self
  }

  pub fn empty(self, says: &str) -> Self {
    let says = Text::new(says).variant(Type::Label.wrapped()).color(Shade::Soft);
    self.below(
      Row::new()
        .size(ALL, ALL)
        .padding(Space::Lg)
        .justify(Justify::Center)
        .align_items(Alignment::Center)
        .child(says),
    )
  }
}

impl From<Pane> for Element {
  fn from(pane: Pane) -> Self {
    let line = || Border::inside(1.0, Shade::Line);
    let title = pane.heading.title.clone();
    let mut heading = Column::new().width(ALL).flex_shrink(0.0).child(pane.heading);
    let mut rest = Column::new().width(ALL).flex(1.0).min_height(0.0);
    match pane.list {
      Some(list) => {
        let list = Column::new().width(ALL).child(list);
        rest = rest.child(match pane.below {
          Some(_) => list.max_height(MOST).border_bottom(line()),
          None => list.max_height(ALL),
        });
      }
      None => heading = heading.border_bottom(line()),
    }
    let below = pane
      .below
      .map(|below| Column::new().width(ALL).flex(1.0).min_height(0.0).child(below));
    Column::new()
      .size(ALL, ALL)
      .clip()
      .rounded(Radius::Xl)
      .background(Shade::Panel)
      .describe("a11y_role", "region")
      .describe("a11y_name", in_one_line(&title))
      .child(heading)
      .child(rest.with_children(below))
      .into()
  }
}
