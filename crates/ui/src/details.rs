mod context;
mod environment;
mod servers;
mod work;

use std::sync::Arc;

use lurq::components::Column;
use lurq::core::ElementRef;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::node::padding::Padding;

pub use self::context::{Context, Held};
pub use self::environment::Environment;
pub use self::servers::{Server, ServerState, Servers};
pub use self::work::{Changes, Helpers, Tasks};
use crate::controls::scroll;
use crate::theme::Space;

const ALL: Dimension = Dimension::Pct(100.0);

const WIDTH: f32 = 300.0;
const FIRST: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Press {
  Project,
  Instructions,
  AddInstructions,
  Changes,
  Helpers,
  Helper(u32),
  Tasks,
  Task(u32),
  Servers,
  SignIn(Arc<str>),
  Reconnect(Arc<str>),
  Cancel(Arc<str>),
}

/// Made once, in `create`, and the same for all cards: a new one in each `render` would render each card each time. With it
/// comes what was pressed, for the cards can go meanwhile and give the focus back later.
pub type OnPress = Arc<dyn Fn(Press, &ElementRef) + Send + Sync>;

/// It fills the room that it is given, which has to have a height, but gets no wider than it is drawn. It scrolls if the
/// cards need more.
pub fn column(cards: impl IntoIterator<Item = impl Into<Element>>) -> Element {
  let cards = Column::new()
    .width(ALL)
    .spacing(Space::Sm)
    .padding(Padding::new().top(Space::Md).right(Space::Md).bottom(Space::Md))
    .with_children(cards);
  Column::new()
    .size(ALL, ALL)
    .max_width(WIDTH)
    .child(scroll(cards).height(ALL))
    .into()
}
