use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use lurq::app::events::MouseEvent;

use crate::clock::Clock;
use crate::theme::height;

pub const DOUBLE: Duration = Duration::from_millis(400);
const NEAR: f32 = height::ROW / 2.0;

/// To lurq the second press of a double click is one more press, of whatever the first one has put into its place.
#[derive(Clone, Default)]
pub struct Presses(Arc<Inner>);

#[derive(Default)]
struct Inner {
  clock: OnceLock<Clock>,
  last: Mutex<Last>,
}

#[derive(Default)]
struct Last {
  before: Option<Press>,
  /// `None` once a key came after it.
  now: Option<Press>,
}

struct Press {
  at: (f32, f32),
  time: u64,
  by: Option<Arc<str>>,
  is_lost: bool,
}

impl Presses {
  /// Whether a control does what it is there for. The same one may be pressed as quickly as somebody likes. A key is always
  /// heard, and so is whoever presses without a pointer, such as a reader of the screen.
  pub fn hears(&self, control: &str) -> bool {
    let Some(clock) = self.0.clock.get() else {
      return true;
    };
    let time = clock.now();
    let mut last = self.lock();
    let Last { before, now: Some(now) } = &mut *last else {
      return true;
    };
    if now.by.is_some() {
      return true;
    }
    now.is_lost = before
      .as_ref()
      .is_some_and(|before| before.by.as_deref() != Some(control) && before.is_followed_by(now.at, time));
    if !now.is_lost {
      now.by = Some(control.into());
      now.time = time;
    }
    !now.is_lost
  }

  pub fn once<F>(&self, control: &str, does: F) -> impl Fn(MouseEvent) + Send + Sync + use<F>
  where
    F: Fn() + Send + Sync + 'static,
  {
    let (presses, control) = (self.clone(), Arc::<str>::from(control));
    move |_| {
      if presses.hears(&control) {
        does();
      }
    }
  }

  pub(crate) fn go_by(&self, clock: &Clock) {
    self.0.clock.get_or_init(|| clock.clone());
  }

  pub(crate) fn pointer_goes_down(&self, event: &MouseEvent) {
    let Some(clock) = self.0.clock.get() else {
      return;
    };
    let (at, time) = ((event.x, event.y), clock.now());
    let mut last = self.lock();
    // The title bar and the window tell of the same press.
    let is_told_already = |now: &Press| now.by.is_none() && (now.at, now.time) == (at, time);
    if last.now.as_ref().is_some_and(is_told_already) {
      return;
    }
    last.is_over();
    last.now = Some(Press {
      at,
      time,
      by: None,
      is_lost: false,
    });
  }

  pub(crate) fn key_goes_down(&self) {
    self.lock().is_over();
  }

  fn lock(&self) -> MutexGuard<'_, Last> {
    self.0.last.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

impl Last {
  /// One that was lost does not count, or whoever goes on pressing would never be heard.
  fn is_over(&mut self) {
    if let Some(now) = self.now.take().filter(|now| !now.is_lost) {
      self.before = Some(now);
    }
  }
}

impl Press {
  fn is_followed_by(&self, (x, y): (f32, f32), time: u64) -> bool {
    let is_near = (x - self.at.0).abs() <= NEAR && (y - self.at.1).abs() <= NEAR;
    // The clock of a computer can be set back.
    let since = time.checked_sub(self.time);
    is_near && since.is_some_and(|since| u128::from(since) < DOUBLE.as_millis())
  }
}
