use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use jiff::{SignedDuration, Timestamp};
use tokio::sync::watch;
use tokio_util::task::AbortOnDropHandle;

use super::updating::Updating;

const DAY: SignedDuration = SignedDuration::from_hours(24);
const NEXT_TRY: SignedDuration = SignedDuration::from_hours(1);

pub struct Daily {
  updating: Arc<Updating>,
  tried: Mutex<Option<Timestamp>>,
  look: Once,
}

impl Daily {
  pub fn new(updating: Arc<Updating>) -> Self {
    Self {
      updating,
      tried: Mutex::default(),
      look: Once::default(),
    }
  }

  pub fn follow(&self) -> watch::Receiver<bool> {
    self.look.runs.subscribe()
  }

  /// Gives when it has to be called again. `None` while something is being done, and if nobody wants it.
  pub fn begins_what_is_due(&self, now: Timestamp) -> Option<Timestamp> {
    if !self.updating.may_look() || self.look.runs() {
      return None;
    }
    let mut tried = locked(&self.tried);
    let next = next(self.updating.looked(), *tried, now);
    if next > now {
      return Some(next);
    }
    *tried = Some(now);
    let updating = self.updating.clone();
    self.look.begins(async move { updating.looks_by_itself().await });
    None
  }
}

#[derive(Default)]
struct Once {
  runs: watch::Sender<bool>,
  task: Mutex<Option<AbortOnDropHandle<()>>>,
}

impl Once {
  fn runs(&self) -> bool {
    *self.runs.borrow()
  }

  fn begins(&self, work: impl Future<Output = ()> + Send + 'static) {
    self.runs.send_replace(true);
    let runs = Runs(self.runs.clone());
    let task = tokio::spawn(async move {
      // Whoever hears that it is over may look at once, and then it has to be, also after a panic.
      let _runs = runs;
      work.await;
    });
    *locked(&self.task) = Some(AbortOnDropHandle::new(task));
  }
}

struct Runs(watch::Sender<bool>);

impl Drop for Runs {
  fn drop(&mut self) {
    self.0.send_replace(false);
  }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
  mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn next(looked: Option<Timestamp>, tried: Option<Timestamp>, now: Timestamp) -> Timestamp {
  // A clock that was set back would have it wait for longer than a day.
  let after = |last: Option<Timestamp>, wait: SignedDuration| last.filter(|last| *last <= now)?.checked_add(wait).ok();
  after(looked, DAY).max(after(tried, NEXT_TRY)).unwrap_or(now)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[tokio::test(flavor = "multi_thread")]
  async fn daily_work_is_over_as_soon_as_somebody_hears_of_it() {
    let once = Once::default();
    let mut hears = once.runs.subscribe();
    for round in 0..200 {
      hears.mark_unchanged();
      once.begins(async move {
        assert!(round % 50 != 49, "it can also break");
      });
      hears.wait_for(|runs| !runs).await.unwrap();
      assert!(!once.runs());
    }
  }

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
