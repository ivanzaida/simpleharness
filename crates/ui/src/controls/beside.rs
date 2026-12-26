use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::app::window::WindowHandle;
use lurq::core::{ElementRect, ElementRef, Signal};
use lurq::node::Element;
use lurq::ui::Tooltip;

use super::{TIP, tip};
use crate::signals::set;
use crate::theme::{Space, Type};

const WIDEST: f32 = 480.0;
const KEPT_FREE_BY_LURQ: f32 = 12.0;
const LEAST: f32 = 120.0;
/// About as wide as most letters of a tip are, with what its lines leave free at their ends.
const LETTER: f32 = 6.5;
/// Whatever stands in it renders when its room is another one, and not with each pixel of a pane that is drawn wider.
const STEP: f32 = 20.0;

#[derive(Clone)]
pub(crate) struct Beside {
  window: WindowHandle,
  frame: ElementRef,
  content: ElementRef,
  room: Signal<Room>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Room {
  Beside { widest: f32 },
  Below,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Outside {
  pub is_below: bool,
  pub away: f32,
  pub room: f32,
}

impl Beside {
  /// Only in `create`. The frame is told where it stands before it is seen.
  pub fn provide(ctx: &mut Ctx) -> Self {
    let window = ctx
      .use_context::<WindowHandle>()
      .expect("the outermost component provides what is around the page");
    let (frame, room) = (ElementRef::new(), Signal::new(Room::Beside { widest: WIDEST }));
    frame.observe_rect_before_paint({
      let (window, room) = (window.clone(), room.clone());
      move |frame| set(&room, Room::of(frame, window.info().logical_width()))
    });
    let beside = Self {
      window,
      frame,
      content: ElementRef::new(),
      room,
    };
    ctx.provide(beside.clone());
    beside
  }

  pub fn of(ctx: &mut Ctx) -> Option<Self> {
    ctx.use_context::<Self>()
  }

  pub fn frame(&self) -> ElementRef {
    self.frame.clone()
  }

  /// What scrolls in the frame. Without it the rows count as not scrolled.
  pub fn content(&self) -> &ElementRef {
    &self.content
  }

  pub fn room(&self) -> Room {
    self.room.get()
  }

  pub fn outside(&self, row: ElementRect) -> Outside {
    let frame = self.frame.bounds();
    let (above, end) = (frame.y, frame.y + frame.height);
    let below = self.window.info().logical_height() - end;
    match below >= above {
      true => Outside {
        is_below: true,
        away: (end - row.y - row.height).max(0.0),
        room: below,
      },
      false => Outside {
        is_below: false,
        away: (row.y - above).max(0.0),
        room: above,
      },
    }
  }

  pub fn tip(&self, says: &str) -> Tooltip {
    let tip = tip(says).over(&self.frame);
    match self.room() {
      Room::Beside { widest } if widest < TIP && !self.has_height_for(says, widest) => tip.placement(Placement::Bottom),
      // Where that has less room than the other side lurq turns it there, and `widest` fits on one of them.
      Room::Beside { widest } => tip.placement(Placement::Right).max_width(widest.min(TIP)),
      Room::Below => tip.placement(Placement::Bottom),
    }
  }

  fn has_height_for(&self, says: &str, widest: f32) -> bool {
    let in_a_line = (widest - 2.0 * Space::Sm.px()) / LETTER;
    let lines = (says.chars().count() as f32 / in_a_line).ceil() + 1.0;
    lines * Type::Caption.wrapped_line() <= self.window.info().logical_height()
  }
}

impl Room {
  fn of(frame: ElementRect, window: f32) -> Self {
    let has = frame.x.max(window - frame.x - frame.width) - KEPT_FREE_BY_LURQ;
    let widest = (has / STEP).floor() * STEP;
    match widest >= LEAST {
      true => Self::Beside {
        widest: widest.min(WIDEST),
      },
      false => Self::Below,
    }
  }
}

pub(crate) fn tip_beside(ctx: &mut Ctx, says: &str) -> Tooltip {
  match Beside::of(ctx) {
    Some(beside) => beside.tip(says),
    None => tip(says),
  }
}

pub fn tipped(says: &str, what: impl Into<Element>) -> Element {
  Tipped::of(says).on(what)
}

#[derive(Clone)]
#[must_use = "it is an element once it is on one"]
pub(crate) struct Tipped {
  says: Arc<str>,
  cut: Vec<ElementRef>,
}

impl PartialEq for Tipped {
  fn eq(&self, other: &Self) -> bool {
    let ids = |tipped: &Self| -> Vec<_> { tipped.cut.iter().map(|cut| cut.focus_signal().id()).collect() };
    self.says == other.says && ids(self) == ids(other)
  }
}

impl Tipped {
  pub fn of(says: &str) -> Self {
    Self {
      says: says.into(),
      cut: Vec::new(),
    }
  }

  /// With several, while any of them is.
  pub fn when_cut(mut self, text: &ElementRef) -> Self {
    self.cut.push(text.clone());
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
    let tip = tip_beside(ctx, &says);
    cut.iter().fold(tip, Tooltip::when_cut).mount(ctx, what)
  }
}
