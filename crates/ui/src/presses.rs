use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::Duration;

use lurq::app::events::MouseEvent;

use crate::clock::{Clock, Frame};
use crate::sight::InPlace;
use crate::theme::height;

pub const DOUBLE: Duration = Duration::from_millis(400);
pub const TO_SEE_IT: Duration = Duration::from_millis(500);
pub const NEAR: f32 = height::ROW / 2.0;

/// A clock knows only to a step of that of Windows when a press was made, so it can say two things of the same one.
const ONE_PRESS: Duration = Duration::from_millis(32);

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
  made: Duration,
  heard: Duration,
  shown_by: Option<Frame>,
  by: Option<Arc<str>>,
  is_lost: bool,
}

struct There {
  name: Arc<str>,
  came_with: Option<Frame>,
}

/// Has to be made in the render that draws the button: it hears no press that was made before this frame was seen.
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
    if now.by.is_some() {
      return true;
    }
    let name = &self.there.name;
    let is_for_another = before
      .as_ref()
      .is_some_and(|before| before.by.as_ref() != Some(name) && before.is_near(now) && before.is_unseen_by(now, time));
    now.is_lost = is_for_another || !is_seen(self.there.came_with.as_ref(), now);
    if !now.is_lost {
      now.by = Some(name.clone());
      now.heard = time;
      now.shown_by = Some(clock.next_frame());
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
        came_with: self.0.clock.get().map(Clock::next_frame),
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

  pub(crate) fn once_in_place<F>(
    &self,
    control: &str,
    place: &InPlace,
    does: F,
  ) -> impl Fn(MouseEvent) + Send + Sync + use<F>
  where
    F: Fn() + Send + Sync + 'static,
  {
    let (control, place) = (self.control(control), place.clone());
    move |event| {
      if !place.hears(&event) {
        control.presses.was_not_meant();
      } else if control.hears() {
        does();
      }
    }
  }

  pub(crate) fn was_not_meant(&self) {
    if let Some(now) = self.lock().now.as_mut().filter(|now| now.by.is_none()) {
      now.is_lost = true;
    }
  }

  pub(crate) fn are_a_double_click(&self) -> bool {
    match &*self.lock() {
      Last {
        before: Some(before),
        now: Some(now),
      } => before.by.is_some() && before.is_near(now) && before.is_unseen_by(now, now.made),
      _ => false,
    }
  }

  pub(crate) fn go_by(&self, clock: &Clock) {
    self.0.clock.get_or_init(|| clock.clone());
  }

  pub(crate) fn passed(&self) -> Duration {
    self.0.clock.get().map_or(Duration::MAX, Clock::passed)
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
      shown_by: None,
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

  /// Also of a line that was there already, for it can have moved below the pointer.
  fn is_unseen_by(&self, next: &Self, heard: Duration) -> bool {
    heard.saturating_sub(self.heard) < DOUBLE || !is_seen(self.shown_by.as_ref(), next)
  }
}

fn is_seen(frame: Option<&Frame>, by: &Press) -> bool {
  frame.is_none_or(|frame| frame.is_seen_at(by.made))
}
