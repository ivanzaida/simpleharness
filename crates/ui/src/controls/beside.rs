use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::app::window::WindowHandle;
use lurq::core::{ElementRect, ElementRef, Signal};
use lurq::node::Element;
use lurq::ui::Tooltip;

use super::{TIP, tip};
use crate::signals::set;

const WIDEST: f32 = 480.0;
/// What a tooltip of lurq keeps free at both of its sides.
const AROUND: f32 = 12.0;
const LEAST: f32 = 120.0;
/// Whatever stands in it renders when its room is another one, and not with each pixel of a pane that is drawn wider.
const STEP: f32 = 20.0;

/// A list, a menu or a column that no tip of what stands in it may lie over.
#[derive(Clone)]
pub(crate) struct Beside {
  frame: ElementRef,
  room: Signal<Room>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Room {
  Beside { widest: f32 },
  Below,
}

impl Beside {
  /// Only in `create`. The frame is told where it stands before it is seen.
  pub fn provide(ctx: &mut Ctx) -> Self {
    let (frame, room) = (ElementRef::new(), Signal::new(Room::Beside { widest: WIDEST }));
    if let Some(window) = ctx.use_context::<WindowHandle>() {
      let room = room.clone();
      frame.observe_rect_before_paint(move |frame| set(&room, Room::of(frame, window.info().logical_width())));
    }
    let beside = Self { frame, room };
    ctx.provide(beside.clone());
    beside
  }

  pub fn of(ctx: &mut Ctx) -> Option<Self> {
    ctx.use_context::<Self>()
  }

  pub fn frame(&self) -> ElementRef {
    self.frame.clone()
  }

  pub fn room(&self) -> Room {
    self.room.get()
  }

  pub fn tip(&self, says: &str) -> Tooltip {
    let tip = tip(says).over(&self.frame);
    match self.room() {
      // Where that has less room than the other side lurq turns it there, and `widest` fits on one of them.
      Room::Beside { widest } => tip.placement(Placement::Right).max_width(widest.min(TIP)),
      Room::Below => tip.placement(Placement::Bottom),
    }
  }
}

impl Room {
  fn of(frame: ElementRect, window: f32) -> Self {
    let has = frame.x.max(window - frame.x - frame.width) - AROUND;
    let widest = (has / STEP).floor() * STEP;
    match widest >= LEAST {
      true => Self::Beside {
        widest: widest.min(WIDEST),
      },
      false => Self::Below,
    }
  }
}

/// Of what stands in a list, a menu or a column it stands beside that.
pub(crate) fn tip_beside(ctx: &mut Ctx, says: &str) -> Tooltip {
  match Beside::of(ctx) {
    Some(beside) => beside.tip(says),
    None => tip(says),
  }
}

/// For what is made before it is put into its list or menu, whose `Ctx` is none that stands there.
pub fn tipped(says: &str, what: impl Into<Element>) -> Element {
  Tipped::of(says).on(what)
}

#[derive(Clone)]
#[must_use = "it is an element once it is on one"]
pub(crate) struct Tipped {
  says: Arc<str>,
  cut: Option<ElementRef>,
}

impl PartialEq for Tipped {
  fn eq(&self, other: &Self) -> bool {
    let cut = |tipped: &Self| tipped.cut.as_ref().map(|cut| cut.focus_signal().id());
    (&self.says, cut(self)) == (&other.says, cut(other))
  }
}

impl Tipped {
  pub fn of(says: &str) -> Self {
    Self {
      says: says.into(),
      cut: None,
    }
  }

  pub fn when_cut(mut self, text: &ElementRef) -> Self {
    self.cut = Some(text.clone());
    self
  }

  pub fn on(self, what: impl Into<Element>) -> Element {
    Element::component_with::<Says>(self, vec![what.into()])
  }
}

struct Says;

impl Component for Says {
  type Props = Tipped;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Tipped { says, cut } = ctx.props::<Tipped>().clone();
    let what = ctx.children().to_vec().pop().unwrap_or_default();
    let mut tip = tip_beside(ctx, &says);
    if let Some(cut) = &cut {
      tip = tip.when_cut(cut);
    }
    tip.mount(ctx, what)
  }
}
