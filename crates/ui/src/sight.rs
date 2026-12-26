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
  shows: Arc<str>,
  went_down: bool,
  came_up: bool,
}

impl InPlace {
  pub fn new(clock: Clock) -> Self {
    Self(Arc::new(Mutex::new(Stood {
      sight: Sight::new(clock),
      at: None,
      shows: Arc::default(),
      went_down: false,
      came_up: false,
    })))
  }

  /// Only in `create`. What somebody scrolls has not moved for them.
  pub fn follow<const N: usize>(ctx: &mut Ctx, row: &ElementRef, all: [&Self; N]) {
    let (beside, all) = (Beside::of(ctx), all.map(Clone::clone));
    row.observe_rect_before_paint(move |row| {
      let top = beside.as_ref().map_or(0.0, |beside| beside.content().bounds().y);
      all.iter().for_each(|own| own.stands_at(row.y - top));
    });
  }

  fn stands_at(&self, y: f32) {
    let mut stood = self.stood();
    if stood.at.is_none_or(|at| (at - y).abs() >= 1.0) {
      stood.at = Some(y);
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
    (stood.went_down, stood.came_up) = (true, false);
    stood.sight.goes_down();
  }

  /// If rows have moved meanwhile, lurq gives the click to the one in which the pointer comes up.
  pub fn comes_up(&self) {
    self.stood().came_up = true;
  }

  pub fn hears(&self, click: &MouseEvent) -> bool {
    let mut stood = self.stood();
    let has_pointer = mem::take(&mut stood.went_down) | mem::take(&mut stood.came_up);
    // A reader of the screen presses without one.
    let is_meant = stood.sight.is_meant(click) || !has_pointer;
    is_meant && stood.sight.is_seen()
  }

  fn stood(&self) -> MutexGuard<'_, Stood> {
    self.0.lock().unwrap_or_else(PoisonError::into_inner)
  }
}
