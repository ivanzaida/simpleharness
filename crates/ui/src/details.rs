mod context;
mod environment;
mod servers;
mod work;

use std::sync::Arc;

use lurq::components::Column;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::node::padding::Padding;
use lurq::ui::Length;

pub use self::context::{Context, Held};
pub use self::environment::Environment;
pub use self::servers::{Server, ServerState, Servers};
pub use self::work::{Changes, Helpers, Tasks};
use crate::controls::scroll;
use crate::theme::Space;

const ALL: Dimension = Dimension::Pct(100.0);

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

/// Made once, in `create`, and the same for all cards: a new one in each `render` would render each card each time.
pub type OnPress = Arc<dyn Fn(Press) + Send + Sync>;

/// It fills the room that it is given, which has to have a height, and scrolls if the cards need more.
pub fn column(cards: impl IntoIterator<Item = impl Into<Element>>) -> Element {
  let cards = Column::new()
    .width(ALL)
    .spacing(Space::Sm)
    .padding(Padding::new().top(Space::Md).right(Space::Md).bottom(Space::Md))
    .with_children(cards);
  scroll(cards).width(Length::Fill).height(Length::Fill).into()
}
