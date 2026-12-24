use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::Duration;

use lurq::app::events::MouseEvent;

use crate::clock::{Clock, Frame};
use crate::theme::height;

pub const DOUBLE: Duration = Duration::from_millis(400);
pub const NEAR: f32 = height::ROW / 2.0;

/// A clock knows only to a step of that of Windows when a press was made, so it can say two things of the same one.
const ONE_PRESS: u64 = 32;

/// To lurq the second press of a double click is one more press, of whatever the first one has put into its place.
#[derive(Clone, Default)]
pub struct Presses(Arc<Inner>);

#[derive(Default)]
struct Inner {
  clock: OnceLock<Clock>,
  last: Mutex<Last>,
  there: Mutex<HashMap<Arc<str>, Weak<There>>>,
}

#[derive(Default)]
struct Last {
  before: Option<Press>,
  /// `None` once a key came after it.
  now: Option<Press>,
}

struct Press {
  at: (f32, f32),
  made: u64,
  heard: u64,
  /// The one that shows what has come of the press.
  followed_by: Option<Frame>,
  by: Option<Arc<str>>,
  is_lost: bool,
}

struct There {
  name: Arc<str>,
  came_with: Option<Frame>,
}

/// Has to be made in the render that draws the button, for it is on the screen from the end of that frame on.
#[derive(Clone)]
pub struct Control {
  presses: Presses,
  there: Arc<There>,
}

impl Control {
  /// A key is always heard, and so is whoever presses without a pointer, such as a reader of the screen.
  pub fn hears(&self) -> bool {
    let Some(clock) = self.presses.0.clock.get() else {
      return true;
    };
    let time = clock.press_was_made();
    let mut last = self.presses.lock();
    let Last { before, now: Some(now) } = &mut *last else {
      return true;
    };
    let name = &self.there.name;
    if !is_over(self.there.came_with.as_ref(), now.made) {
      now.is_lost = now.by.is_none();
      return false;
    }
    if now.by.is_some() {
      return true;
    }
    now.is_lost = before
      .as_ref()
      .is_some_and(|before| before.by.as_ref() != Some(name) && before.is_near(now) && before.is_unseen_by(now, time));
    if !now.is_lost {
      now.by = Some(name.clone());
      now.heard = time;
      now.followed_by = Some(clock.frame());
    }
    !now.is_lost
  }
}

impl Presses {
  /// As long as an earlier one of this name is still held by what is on the screen, this is the same, drawn again.
  pub fn control(&self, name: &str) -> Control {
    let mut all = self.there();
    let there = all.get(name).and_then(Weak::upgrade).unwrap_or_else(|| {
      let there = Arc::new(There {
        name: name.into(),
        came_with: self.0.clock.get().map(Clock::frame),
      });
      all.insert(there.name.clone(), Arc::downgrade(&there));
      there
    });
    Control {
      presses: self.clone(),
      there,
    }
  }

  pub fn once<F>(&self, control: &str, does: F) -> impl Fn(MouseEvent) + Send + Sync + use<F>
  where
    F: Fn() + Send + Sync + 'static,
  {
    let control = self.control(control);
    move |_| {
      if control.hears() {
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
    self.there().retain(|_, control| control.strong_count() > 0);
    let (at, made) = ((event.x, event.y), clock.press_was_made());
    let mut last = self.lock();
    // The title bar and the window tell of the same press.
    let is_told_already = |now: &Press| now.by.is_none() && now.at == at && now.made.abs_diff(made) <= ONE_PRESS;
    if last.now.as_ref().is_some_and(is_told_already) {
      return;
    }
    last.is_over();
    last.now = Some(Press {
      at,
      made,
      heard: made,
      followed_by: None,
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

  fn there(&self) -> MutexGuard<'_, HashMap<Arc<str>, Weak<There>>> {
    self.0.there.lock().unwrap_or_else(PoisonError::into_inner)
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
  fn is_near(&self, next: &Self) -> bool {
    let ((x, y), (next_x, next_y)) = (self.at, next.at);
    (next_x - x).abs() <= NEAR && (next_y - y).abs() <= NEAR
  }

  /// Whether whoever pressed `next` cannot have seen what came of this one. A line that was there already can have moved below
  /// the pointer.
  fn is_unseen_by(&self, next: &Self, heard: u64) -> bool {
    // The clock of a computer can be set back.
    let since = heard.checked_sub(self.heard);
    let is_double = since.is_some_and(|since| u128::from(since) < DOUBLE.as_millis());
    is_double || !is_over(self.followed_by.as_ref(), next.made)
  }
}

fn is_over(frame: Option<&Frame>, time: u64) -> bool {
  let over = frame.and_then(|frame| frame.get());
  over.is_none_or(|over| *over <= time)
}
