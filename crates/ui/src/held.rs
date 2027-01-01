use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::MouseEvent;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element, HitTestBehavior};

use crate::signals::set;

const ALL: Dimension = Dimension::Pct(100.0);

type Moves = Arc<dyn Fn(f32) + Send + Sync>;

/// What is held with the pointer and goes along with it. A drag of lurq does not begin where a text that can be selected
/// stands at the same height, see `docs/lurq-faults.md`.
#[derive(Clone)]
pub struct Held(Arc<Inner>);

struct Inner {
  is_held: Signal<bool>,
  moves: Mutex<Option<Moves>>,
}

impl Held {
  pub(crate) fn provide(ctx: &mut Ctx) {
    ctx.provide(Self(Arc::new(Inner {
      is_held: Signal::new(false),
      moves: Mutex::default(),
    })));
  }

  pub(crate) fn of(ctx: &mut Ctx) -> Self {
    ctx.use_context().expect("`Around::provide` has provided it")
  }

  pub(crate) fn begins(&self, moves: Moves) {
    self.becomes(Some(moves));
  }

  pub(crate) fn ends(&self) {
    self.becomes(None);
  }

  fn becomes(&self, moves: Option<Moves>) {
    let is_held = moves.is_some();
    *self.0.moves.lock().unwrap_or_else(PoisonError::into_inner) = moves;
    set(&self.0.is_held, is_held);
  }

  fn moves(&self, to: f32) {
    let moves = self.0.moves.lock().unwrap_or_else(PoisonError::into_inner).clone();
    if let Some(moves) = moves {
      moves(to);
    }
  }
}

/// Lies over the whole window as long as something is held, so that nothing else hears of the pointer.
pub(crate) struct Over(Held);

impl Component for Over {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self(Held::of(ctx))
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    let layer = Column::new().size(ALL, ALL);
    if !self.0.0.is_held.get() {
      return layer.hit_test(HitTestBehavior::None);
    }
    let held = self.0.clone();
    layer
      .cursor(CursorIcon::EwResize)
      .on_mouse_move(move |event: MouseEvent| held.moves(event.x))
  }
}
