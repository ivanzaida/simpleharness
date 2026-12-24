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
pub use self::list::{List, Picked, Refused};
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
    rest: None,
  }
}

#[must_use = "it is an element once it is put into one"]
pub struct Pane {
  heading: Heading,
  list: Option<Element>,
  below: Option<Element>,
  rest: Option<Element>,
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
    self.below(nothing(says))
  }

  /// In place of the other two, for a component that gives both as `halves`.
  pub fn holds(mut self, rest: impl Into<Element>) -> Self {
    self.rest = Some(rest.into());
    self
  }
}

/// What is below has to scroll by itself.
pub fn halves(list: impl Into<Element>, below: Option<Element>) -> Element {
  parts(Some(list.into()), below).size(ALL, ALL).into()
}

pub fn nothing(says: &str) -> Element {
  let says = Text::new(says).variant(Type::Label.wrapped()).color(Shade::Soft);
  Row::new()
    .size(ALL, ALL)
    .padding(Space::Lg)
    .justify(Justify::Center)
    .align_items(Alignment::Center)
    .child(Column::new().flex_shrink(1.0).min_width(0.0).child(says))
    .into()
}

fn parts(list: Option<Element>, below: Option<Element>) -> Column {
  let list = list.map(|list| {
    let list = Column::new().width(ALL).child(list);
    match below {
      Some(_) => list.max_height(MOST).border_bottom(line()),
      None => list.max_height(ALL),
    }
  });
  let below = below.map(|below| Column::new().width(ALL).flex(1.0).min_height(0.0).child(below));
  Column::new().with_children(list).with_children(below)
}

fn line() -> Border {
  Border::inside(1.0, Shade::Line)
}

impl From<Pane> for Element {
  fn from(pane: Pane) -> Self {
    let title = pane.heading.title.clone();
    let has_list = pane.list.is_some() || pane.rest.is_some();
    let mut heading = Column::new().width(ALL).flex_shrink(0.0).child(pane.heading);
    if !has_list {
      heading = heading.border_bottom(line());
    }
    let rest = match pane.rest {
      Some(rest) => Column::new().child(rest),
      None => parts(pane.list, pane.below),
    };
    Column::new()
      .size(ALL, ALL)
      .clip()
      .rounded(Radius::Xl)
      .background(Shade::Panel)
      .describe("a11y_role", "region")
      .describe("a11y_name", in_one_line(&title))
      .child(heading)
      .child(rest.width(ALL).flex(1.0).min_height(0.0))
      .into()
  }
}
