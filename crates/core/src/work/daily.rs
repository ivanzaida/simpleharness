//! What a runner does by itself once a day, however often it is started. It keeps no runner from ending.

use std::sync::{Arc, Mutex, PoisonError};

use jiff::{SignedDuration, Timestamp};
use tokio::sync::watch;
use tokio_util::task::AbortOnDropHandle;

use super::updating::Updating;

const DAY: SignedDuration = SignedDuration::from_hours(24);
const NEXT_TRY: SignedDuration = SignedDuration::from_hours(1);

pub struct Daily {
  updating: Arc<Updating>,
  looks: Mutex<Looks>,
  done: watch::Sender<()>,
}

#[derive(Default)]
struct Looks {
  tried: Option<Timestamp>,
  task: Option<AbortOnDropHandle<()>>,
}

impl Daily {
  pub fn new(updating: Arc<Updating>) -> Self {
    Self {
      updating,
      looks: Mutex::default(),
      done: watch::Sender::default(),
    }
  }

  /// Changes when something is done that was due.
  pub fn follow(&self) -> watch::Receiver<()> {
    self.done.subscribe()
  }

  /// Gives when it has to be called again. `None` while something is being done, and if nobody wants it.
  pub fn begins_what_is_due(&self, now: Timestamp) -> Option<Timestamp> {
    let mut looks = self.looks.lock().unwrap_or_else(PoisonError::into_inner);
    if !self.updating.may_look() || looks.task.as_ref().is_some_and(|task| !task.is_finished()) {
      return None;
    }
    let next = next(self.updating.looked(), looks.tried, now);
    if next > now {
      return Some(next);
    }
    looks.tried = Some(now);
    let (updating, done) = (self.updating.clone(), self.done.clone());
    let look = tokio::spawn(async move {
      updating.looks_by_itself().await;
      drop(updating);
      done.send_replace(());
    });
    looks.task = Some(AbortOnDropHandle::new(look));
    None
  }
}

fn next(looked: Option<Timestamp>, tried: Option<Timestamp>, now: Timestamp) -> Timestamp {
  // A clock that was set back would have it wait for longer than a day.
  let after = |last: Option<Timestamp>, wait: SignedDuration| last.filter(|last| *last <= now)?.checked_add(wait).ok();
  after(looked, DAY).max(after(tried, NEXT_TRY)).unwrap_or(now)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn daily_look_comes_a_day_after_the_last_and_an_hour_after_one_that_failed() {
    let at = |hour: i64| Timestamp::from_second(hour * 3600).unwrap();
    for (looked, tried, now, is) in [
      (None, None, 100, 100),
      (Some(90), None, 100, 114),
      (Some(90), Some(90), 100, 114),
      (Some(70), None, 100, 94),
      (Some(70), Some(100), 100, 101),
      (Some(500), Some(500), 100, 100),
    ] {
      let next = next(looked.map(at), tried.map(at), at(now));
      assert_eq!(next, at(is), "{looked:?} {tried:?}");
    }
  }
}
