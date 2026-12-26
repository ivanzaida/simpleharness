use std::mem;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use lurq::app::ctx::Ctx;
use lurq::app::events::MouseEvent;
use lurq::core::ElementRef;

use crate::clock::Clock;
use crate::controls::Beside;
use crate::presses::TO_SEE_IT;

/// A press can have been meant for what was there before.
pub(crate) struct Sight {
  clock: Clock,
  look: u64,
  since: Duration,
  is_laid_out: bool,
  pressed_at: Option<u64>,
}

impl Sight {
  pub fn new(clock: Clock) -> Self {
    Self {
      since: clock.passed(),
      clock,
      look: 0,
      is_laid_out: false,
      pressed_at: None,
    }
  }

  pub fn is_another(&mut self) {
    self.look += 1;
    self.since = self.clock.passed();
    self.is_laid_out = false;
  }

  /// The time counts from here, for a very long text takes some to be laid out.
  pub fn is_laid_out(&mut self) {
    if !self.is_laid_out {
      self.is_laid_out = true;
      self.since = self.clock.passed();
    }
  }

  pub fn is_seen(&self) -> bool {
    self.clock.passed().saturating_sub(self.since) >= TO_SEE_IT
  }

  pub fn goes_down(&mut self) {
    self.pressed_at = self.is_seen().then_some(self.look);
  }

  pub fn is_meant(&mut self, click: &MouseEvent) -> bool {
    let pressed_at = self.pressed_at.take();
    click.from_keyboard || pressed_at == Some(self.look)
  }
}

/// Rows push each other away, and "Stop" becomes "Go on" where it is.
#[derive(Clone)]
pub(crate) struct InPlace(Arc<Mutex<Stood>>);

struct Stood {
  sight: Sight,
  at: Option<f32>,
  on_screen: f32,
  content_height: f32,
  view_height: f32,
  shows: Arc<str>,
  went_down: bool,
}

impl InPlace {
  pub fn new(clock: Clock) -> Self {
    Self(Arc::new(Mutex::new(Stood {
      sight: Sight::new(clock),
      at: None,
      on_screen: 0.0,
      content_height: 0.0,
      view_height: 0.0,
      shows: Arc::default(),
      went_down: false,
    })))
  }

  /// Only in `create`. What somebody scrolls has not moved for them.
  pub fn follow<const N: usize>(ctx: &mut Ctx, row: &ElementRef, all: [&Self; N]) {
    let (beside, all) = (Beside::of(ctx), all.map(Clone::clone));
    row.observe_rect_before_paint(move |row| {
      let content = beside.as_ref().map(|beside| beside.content().bounds());
      let view = beside.as_ref().map(|beside| beside.frame().bounds());
      let (top, content_height, view_height) = content.map_or((0.0, 0.0, 0.0), |content| {
        (content.y, content.height, view.map_or(0.0, |view| view.height))
      });
      all
        .iter()
        .for_each(|own| own.stands_at(row.y - top, row.y, content_height, view_height));
    });
  }

  fn stands_at(&self, y: f32, on_screen: f32, content_height: f32, view_height: f32) {
    let mut stood = self.stood();
    let is_first = stood.at.is_none();
    let has_another_place = stood.at.is_none_or(|at| (at - y).abs() >= 1.0);
    let has_another_height = !is_first
      && ((stood.content_height - content_height).abs() >= 1.0 || (stood.view_height - view_height).abs() >= 1.0);
    let has_another_screen_place = !is_first && (stood.on_screen - on_screen).abs() >= 1.0;
    stood.at = Some(y);
    stood.on_screen = on_screen;
    stood.content_height = content_height;
    stood.view_height = view_height;
    if has_another_place || has_another_height && has_another_screen_place {
      stood.sight.is_another();
    }
  }

  pub fn shows(&self, what: &str) {
    let mut stood = self.stood();
    if *stood.shows != *what {
      stood.shows = what.into();
      stood.sight.is_another();
    }
  }

  pub fn goes_down(&self) {
    let mut stood = self.stood();
    stood.went_down = true;
    stood.sight.goes_down();
  }

  pub fn forget_goes_down(&self) {
    self.stood().went_down = false;
  }

  pub fn hears(&self, click: &MouseEvent) -> bool {
    let mut stood = self.stood();
    let has_pointer = mem::take(&mut stood.went_down);
    // A reader of the screen presses without one.
    let is_meant = stood.sight.is_meant(click) || !has_pointer;
    is_meant && stood.sight.is_seen()
  }

  fn stood(&self) -> MutexGuard<'_, Stood> {
    self.0.lock().unwrap_or_else(PoisonError::into_inner)
  }
}
