mod browser;
mod context;
mod environment;
mod heading;
mod held;
mod servers;
mod usage;
mod work;

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::ElementRef;
use lurq::layout::layout_kind::ScrollState;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::node::padding::Padding;

pub use self::browser::{Browser, Page};
pub use self::context::{Context, Held};
pub use self::environment::{Environment, OwnWorktree};
pub use self::held::{HeldFile, HeldFiles};
pub(crate) use self::servers::helps;
pub use self::servers::{Server, ServerState, Servers};
pub use self::usage::Usage;
pub use self::work::{Changes, Helpers, Tasks};
use crate::controls::{Beside, scroll};
use crate::motion::{HoldsStill, unfolds};
use crate::theme::Space;

const ALL: Dimension = Dimension::Pct(100.0);

const WIDTH: f32 = 300.0;
/// Over the chat the cards are as wide as beside it, and have the same room on both sides.
pub const WIDTH_OVER: f32 = WIDTH - Space::Md.px() + 2.0 * Space::Sm.px();
const FIRST: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Press {
  Project,
  Instructions,
  AddInstructions,
  Browser,
  Page(u64),
  Changes,
  Usage,
  Helpers,
  Helper(u32),
  Tasks,
  Task(u32),
  Held(u64),
  Servers,
  SignIn(Arc<str>),
  Reconnect(Arc<str>),
  Cancel(Arc<str>),
}

/// Made once, in `create`, and the same for all cards: a new one in each `render` would render each card each time.
pub type OnPress = Arc<dyn Fn(Press, &ElementRef) + Send + Sync>;

pub fn card_if_any(card: Option<impl Into<Element>>) -> Element {
  unfolds("card", card.map(Into::into)).above(Space::Sm.px()).into()
}

/// Each of the cards has to be of [`card_if_any`]. It fills the room that it is given, which has to have a height, but gets no
/// wider than it is drawn. It scrolls if the cards need more.
pub fn column(cards: impl IntoIterator<Item = impl Into<Element>>) -> Element {
  drawn(false, cards)
}

/// The same column, only as high as its cards. It scrolls if it is given less.
pub fn column_over(cards: impl IntoIterator<Item = impl Into<Element>>) -> Element {
  drawn(true, cards)
}

fn drawn(lies_over: bool, cards: impl IntoIterator<Item = impl Into<Element>>) -> Element {
  Element::component_with::<Drawn>(lies_over, cards.into_iter().map(Into::into).collect())
}

struct Drawn {
  beside: Beside,
  scroll: ScrollState,
  holds: HoldsStill,
}

impl Component for Drawn {
  type Props = bool;

  fn create(ctx: &mut Ctx) -> Self {
    let scroll = ScrollState::new();
    let beside = Beside::provide(ctx);
    let holds = HoldsStill::in_scroll(ctx, &scroll, beside.frame());
    ctx.provide(holds.clone());
    Self { beside, scroll, holds }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    self.holds.is_followed();
    let lies_over = *ctx.props::<bool>();
    // Each card brings its distance to what is above it.
    let around = match lies_over {
      true => Padding::horizontal(Space::Sm).bottom(Space::Sm),
      false => {
        let above = Space::Md.px() - Space::Sm.px();
        Padding::new().top(above).right(Space::Md).bottom(Space::Md)
      }
    };
    let cards = Column::new()
      .width(ALL)
      .padding(around)
      .ref_element(self.beside.content().clone())
      .with_children(ctx.children().to_vec());
    let cards = scroll(cards).scroll_state(self.scroll.clone());
    let frame = Column::new().width(ALL).ref_element(self.beside.frame());
    match lies_over {
      true => frame
        .max_width(WIDTH_OVER)
        .flex_shrink(1.0)
        .min_height(0.0)
        .child(cards.shrinks().bar_in(ctx, Space::Sm)),
      false => {
        let frame = frame.height(ALL).max_width(WIDTH);
        frame.child(cards.height(ALL).bar_in(ctx, Space::Md))
      }
    }
  }
}
