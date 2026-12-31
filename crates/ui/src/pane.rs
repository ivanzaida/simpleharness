mod choices;
mod item;
mod list;
mod sum;
mod tabs;

use lurq::components::{Column, Row, Text};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::node::border::Border;
use lurq::node::dimension::Dimension;

pub use self::choices::{Choice, Choices};
pub use self::item::{File, GoesOn, Helper, Item, NotApplied, OnDisk, Room, Says, Stands, Task};
pub(crate) use self::item::{begin, from_the_left, in_one_line, joined};
pub use self::list::{List, Picked, WhyNotStopped};
pub(crate) use self::list::{Listed, Places};
pub use self::sum::Sum;
pub use self::tabs::{PaneTabs, Press, Tab};
use crate::theme::{Radius, Shade, Space, Type};

const ALL: Dimension = Dimension::Pct(100.0);

/// Six rows and "Show more" have room in it from a window of 600 on.
const MOST: Dimension = Dimension::Pct(55.0);

/// It fills the room that it is given, which has to have a height.
pub fn pane(sum: Sum) -> Pane {
  Pane {
    sum,
    list: None,
    below: None,
    rest: None,
  }
}

#[must_use = "it is an element once it is put into one"]
pub struct Pane {
  sum: Sum,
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
    let rest = match pane.rest {
      Some(rest) => Column::new().child(rest),
      None => parts(pane.list, pane.below),
    };
    Column::new()
      .size(ALL, ALL)
      .with_children(pane.sum.drawn())
      .child(rest.width(ALL).flex(1.0).min_height(0.0))
      .into()
  }
}

/// What is in front stands below its tab, or in an empty pane what can be opened there.
pub fn framed(tabs: PaneTabs, holds: impl Into<Element>) -> Element {
  let front = tabs.tabs.iter().find(|tab| Some(&tab.key) == tabs.front.as_ref());
  let name = front.map(|tab| in_one_line(&tab.name));
  let mut holds = Column::new().width(ALL).flex(1.0).min_height(0.0).child(holds);
  if let Some(name) = name {
    holds = holds.describe("a11y_role", "tabpanel").describe("a11y_name", name);
  }
  Column::new()
    .size(ALL, ALL)
    .clip()
    .rounded(Radius::Xl)
    .background(Shade::Panel)
    .child(tabs)
    .child(holds)
    .into()
}
