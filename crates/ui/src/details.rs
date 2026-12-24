mod context;
mod environment;
mod servers;
mod work;

use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::node::padding::Padding;
use lurq::ui::Length;

pub use self::context::{Context, Held};
pub use self::environment::Environment;
pub use self::servers::{Server, ServerState, Servers};
pub use self::work::{Changes, Helpers, Tasks};
use crate::controls::scroll;
use crate::i18n::Words;
use crate::keys::Keys;
use crate::rows::show_more;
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

/// Made once, in `create`, and the same for all cards: a new one in each `render` would render each card each time.
pub type OnPress = Arc<dyn Fn(Press) + Send + Sync>;

fn folding(ctx: &mut Ctx, id: impl Into<Arc<str>>, open: &Signal<bool>, mut rows: Vec<Element>) -> Column {
  let (id, is_open) = (id.into(), open.get());
  let hidden = rows.len().saturating_sub(FIRST);
  if !is_open {
    rows.truncate(FIRST);
  }
  let more = (hidden > 0).then(|| {
    let (keys, open, own) = (Keys::of(ctx), open.clone(), id.clone());
    show_more(&Words::of(ctx), &id, (!is_open).then_some(hidden), move || {
      if keys.presses().hears(&own) {
        open.set(!is_open);
      }
    })
  });
  Column::new()
    .child(Column::new().with_children(rows))
    .with_children(more)
}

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
    .child(scroll(cards).height(Length::Fill))
    .into()
}
