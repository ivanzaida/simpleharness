use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use lurq::app::ctx::{Ctx, FrameCallback};
use lurq::components::{Column, Row, Stack};
use lurq::core::ElementRefMut;
use lurq::layout::StackAlignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::dimension::Dimension;
use lurq::node::{Element, HitTestBehavior};
use simpleharness_ui::motion::{DrawnUntil, Slides, slides_over};
use simpleharness_ui::sidebar;
use simpleharness_ui::title_bar::BeforeTitle;
use simpleharness_ui::window::HasLights;

use crate::frame::room::focus::lock;
use crate::frame::room::{DETAILS, GAP, Stands};

const ALL: Dimension = Dimension::Pct(100.0);
pub const FROM_THE_LEFT: f32 = -24.0;
pub const FROM_THE_RIGHT: f32 = 24.0;
/// What a chat opens by itself is there only after the frame in which one came to it.
const FRAMES_AT_ONCE: u8 = 2;

/// What stands beside the chat takes its room bit by bit. The chat has its new width from the first frame on, for its text to
/// wrap only once, and stays in the middle of the room that it has.
pub struct Sliding {
  rooms: Arc<Rooms>,
  slides: Slides<3>,
  is_resized: AtomicBool,
  at_once: Arc<AtomicU8>,
  calms: FrameCallback,
}

#[derive(Default)]
struct Rooms {
  sidebar: ElementRefMut,
  before_title: BeforeTitle,
  chat: ElementRefMut,
  details: ElementRefMut,
  before_details: ElementRefMut,
  cards: Mutex<Cards>,
  beside_panes: ElementRefMut,
  panes: ElementRefMut,
  are_panes_beside: AtomicBool,
}

/// Where a pane takes the place of the cards, it comes over them, and they stay where they are. Where both have room, they go
/// along with the end of the chat.
#[derive(Clone, Copy, Default)]
struct Cards {
  are_there: bool,
  go_along: bool,
  panes_beside: f32,
}

impl Cards {
  fn goes(&mut self, are_there: bool, panes: f32) {
    if self.are_there != are_there {
      self.go_along = false;
    } else if are_there && panes != self.panes_beside {
      self.go_along = true;
    }
    if are_there {
      self.panes_beside = panes;
    }
    self.are_there = are_there;
  }

  fn before(self, details: f32, panes: f32) -> f32 {
    match self.go_along {
      true => 0.0,
      false => (panes - self.panes_beside - (DETAILS - details)).max(0.0),
    }
  }
}

#[derive(Clone, Copy)]
pub struct Beside {
  pub window: f32,
  pub has_sidebar: bool,
  pub has_details: bool,
  pub covers_details: bool,
  pub panes: Option<Stands>,
}

impl Beside {
  fn sidebar(self) -> f32 {
    if self.has_sidebar { sidebar::WIDTH } else { GAP }
  }

  fn details(self) -> f32 {
    if self.has_details { DETAILS } else { 0.0 }
  }

  pub fn panes(self) -> f32 {
    match self.panes {
      Some(Stands::Beside(width)) => GAP + width + GAP,
      _ => GAP,
    }
  }
}

impl Rooms {
  fn take(&self, now: Option<[f32; 3]>, has_lights: &HasLights) {
    let sets = |room: &ElementRefMut, wide: Option<f32>| room.set_size(wide.map(Dimension::Px), None);
    let Some([sidebar, details, panes]) = now else {
      let all = [
        &self.sidebar,
        &self.chat,
        &self.details,
        &self.before_details,
        &self.beside_panes,
        &self.panes,
      ];
      all.into_iter().for_each(|room| sets(room, None));
      self.before_title.goes_with(None, has_lights.get());
      return;
    };
    sets(&self.sidebar, Some(sidebar));
    let part = (sidebar - GAP) / (sidebar::WIDTH - GAP);
    self.before_title.goes_with(Some(part), has_lights.get());
    sets(&self.details, Some(details));
    sets(&self.before_details, Some(lock(&self.cards).before(details, panes)));
    sets(&self.beside_panes, Some(panes));
    let are_beside = self.are_panes_beside.load(Ordering::Relaxed);
    sets(&self.panes, are_beside.then_some(panes));
  }
}

impl Sliding {
  pub fn new(ctx: &mut Ctx) -> Self {
    let (rooms, has_lights) = (Arc::new(Rooms::default()), HasLights::of(ctx));
    let slides = Slides::of(ctx, {
      let rooms = rooms.clone();
      move |now| rooms.take(now, &has_lights)
    });
    let at_once = Arc::new(AtomicU8::new(FRAMES_AT_ONCE));
    let calms = ctx.on_frame({
      let at_once = at_once.clone();
      move |_| {
        let left = at_once.load(Ordering::Relaxed).saturating_sub(1);
        at_once.store(left, Ordering::Relaxed);
        left > 0
      }
    });
    Self {
      rooms,
      slides,
      is_resized: AtomicBool::new(false),
      at_once,
      calms,
    }
  }

  pub fn before_title(&self) -> &BeforeTitle {
    &self.rooms.before_title
  }

  pub fn is_resized(&self) {
    self.is_resized.store(true, Ordering::Relaxed);
    self.slides.stop();
  }

  pub fn is_laid_out(&self) {
    self.is_resized.store(false, Ordering::Relaxed);
  }

  pub fn comes_to_another_page(&self) {
    self.at_once.store(FRAMES_AT_ONCE, Ordering::Relaxed);
    self.calms.start();
    self.slides.stop();
  }

  pub fn is_calm(&self) -> bool {
    self.at_once.load(Ordering::Relaxed) == 0 && !self.is_resized.load(Ordering::Relaxed)
  }

  pub fn goes(&self, ctx: &Ctx, beside: Beside, is_as_reckoned: bool) -> Now<'_> {
    let moves = self.is_calm() && is_as_reckoned && !ctx.reduced_motion();
    if let Some(stands) = beside.panes {
      let are_beside = matches!(stands, Stands::Beside(_));
      self.rooms.are_panes_beside.store(are_beside, Ordering::Relaxed);
    }
    lock(&self.rooms.cards).goes(beside.has_details, beside.panes());
    self
      .slides
      .go([beside.sidebar(), beside.details(), beside.panes()], moves);
    let is_moving = self.slides.are_moving();
    let chat = beside.window - beside.sidebar() - beside.details() - beside.panes();
    let chat = is_moving.then_some(Dimension::Px(chat));
    self.rooms.chat.set_size(chat, None);
    Now {
      rooms: &self.rooms,
      beside,
      moves,
      is_moving,
    }
  }
}

pub struct Now<'s> {
  rooms: &'s Rooms,
  beside: Beside,
  moves: bool,
  is_moving: bool,
}

impl Now<'_> {
  pub fn sidebar(&self, ctx: &Ctx, sidebar: Option<Element>) -> Stack {
    let is_there = sidebar.is_some();
    let sidebar = sidebar.map(|sidebar| place(ctx, "place-of-sidebar", sidebar::WIDTH, sidebar));
    let room = Stack::new()
      .ref_element(self.rooms.sidebar.clone())
      .width(self.beside.sidebar())
      .height(ALL)
      .flex_shrink(0.0)
      .stack_align(StackAlignment::TopEnd)
      .presence()
      .opacity(self.seen(is_there));
    let room = if self.cuts_off(is_there) { room.clip() } else { room };
    room.with_children(sidebar)
  }

  pub fn chat(&self, holds: impl Into<Element>) -> Stack {
    let room = Stack::new()
      .flex(1.0)
      .min_width(0.0)
      .height(ALL)
      .stack_align(StackAlignment::TopCenter);
    let room = if self.is_moving { room.clip() } else { room };
    room.child(
      Row::new()
        .ref_element(self.rooms.chat.clone())
        .size(ALL, ALL)
        .flex_shrink(0.0)
        .child(holds),
    )
  }

  pub fn details(&self, ctx: &Ctx, details: Option<Element>) -> Row {
    let is_there = details.is_some();
    let details = details.map(|details| {
      let place = place(ctx, "place-of-details", DETAILS, details);
      place.inert(self.beside.covers_details)
    });
    let before = Row::new()
      .ref_element(self.rooms.before_details.clone())
      .width(0.0)
      .flex_shrink(0.0);
    let room = Row::new()
      .ref_element(self.rooms.details.clone())
      .width(self.beside.details())
      .height(ALL)
      .flex_shrink(0.0)
      .presence()
      .opacity(self.seen(is_there));
    let room = if self.cuts_off(is_there) { room.clip() } else { room };
    room.child(before).with_children(details)
  }

  pub fn beside_panes(&self) -> Column {
    Column::new()
      .ref_element(self.rooms.beside_panes.clone())
      .width(self.beside.panes())
      .flex_shrink(0.0)
  }

  pub fn panes(&self, ctx: &Ctx, panes: Option<Element>) -> Row {
    let is_there = panes.is_some();
    let are_beside = self.rooms.are_panes_beside.load(Ordering::Relaxed);
    let room = Column::new()
      .ref_element(self.rooms.panes.clone())
      .height(ALL)
      .flex_shrink(0.0)
      .hit_test(HitTestBehavior::ContentOnly);
    let room = match self.beside.panes {
      Some(Stands::Beside(_)) => room.width(self.beside.panes()),
      _ => room.width(ALL),
    };
    let slides = are_beside && (is_there || self.is_moving);
    let room = slides_over(room, FROM_THE_RIGHT, is_there || slides, self.moves && !are_beside);
    let room = if are_beside && self.cuts_off(is_there) {
      room.clip()
    } else {
      room
    };
    let panes = panes.map(|panes| {
      let held = Column::new()
        .key("panes")
        .height(ALL)
        .flex_shrink(0.0)
        .hit_test(HitTestBehavior::ContentOnly)
        .child(panes);
      match are_beside {
        true => DrawnUntil::Closed.holds(ctx, held.width(self.beside.panes())),
        false => DrawnUntil::Faded.holds(ctx, held.width(ALL)),
      }
    });
    layer().justify(Justify::End).child(room.with_children(panes))
  }

  pub fn over(&self, ctx: &Ctx, key: &str, from: f32, over: Option<Element>) -> Column {
    let is_there = over.is_some();
    let over = over.map(|over| {
      let held = Column::new().key("over").size(ALL, ALL);
      DrawnUntil::Faded.holds(ctx, held.hit_test(HitTestBehavior::ContentOnly).child(over))
    });
    let room = Column::new()
      .key(key)
      .size(ALL, ALL)
      .hit_test(HitTestBehavior::ContentOnly);
    slides_over(room, from, is_there, self.moves).with_children(over)
  }

  fn cuts_off(&self, is_there: bool) -> bool {
    self.is_moving || !is_there
  }

  /// lurq draws what is gone for as long as it would slide, also where all is at once.
  fn seen(&self, is_there: bool) -> f32 {
    if is_there || self.is_moving { 1.0 } else { 0.0 }
  }
}

fn place(ctx: &Ctx, id: &str, wide: f32, holds: Element) -> Column {
  let place = Column::new()
    .key(id)
    .id(id)
    .size(wide, ALL)
    .flex_shrink(0.0)
    .child(holds);
  DrawnUntil::Closed.holds(ctx, place)
}

fn layer() -> Row {
  Row::new().size(ALL, ALL).hit_test(HitTestBehavior::ContentOnly)
}
