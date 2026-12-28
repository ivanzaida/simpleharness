use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};
use std::{fs, io};

use jiff::{Timestamp, ZonedDateTime};
use tokio::sync::watch;

use super::Clock;

/// A Mac tells nobody without a window that it was asleep or that its clock was set. So somebody looks this often, for as
/// long as anything waits for a time.
const LOOKS: Duration = Duration::from_secs(5);
/// Two clocks never go quite alike, and to read both takes a moment.
const ALIKE: Duration = Duration::from_millis(500);
const ZONE: &str = "/etc/localtime";

#[derive(Default)]
pub struct MacClock {
  tells: watch::Sender<()>,
  watcher: OnceLock<Option<Watcher>>,
}

struct Watcher(Arc<Shared>);

#[derive(Default)]
struct Shared {
  waits: Mutex<Waits>,
  changed: Condvar,
}

#[derive(Default)]
struct Waits {
  wakes_at: Option<Timestamp>,
  is_over: bool,
}

impl Clock for MacClock {
  fn now(&self) -> ZonedDateTime {
    ZonedDateTime::now()
  }

  fn follow(&self) -> watch::Receiver<()> {
    self.tells.subscribe()
  }

  fn wakes_at(&self, time: Timestamp) {
    let watcher = self.watcher.get_or_init(|| {
      let begun = Watcher::begin(self.tells.clone());
      begun
        .inspect_err(|error| tracing::error!(%error, "nobody watches the clock, and nothing goes at its time"))
        .ok()
    });
    if let Some(Watcher(shared)) = watcher {
      shared.lock().wakes_at = Some(time);
      shared.changed.notify_one();
    }
  }
}

impl Watcher {
  fn begin(tells: watch::Sender<()>) -> io::Result<Self> {
    let shared = Arc::<Shared>::default();
    let own = shared.clone();
    thread::Builder::new()
      .name("clock".into())
      .spawn(move || own.watch(&tells))?;
    Ok(Self(shared))
  }
}

impl Drop for Watcher {
  fn drop(&mut self) {
    self.0.lock().is_over = true;
    self.0.changed.notify_one();
  }
}

impl Shared {
  fn lock(&self) -> MutexGuard<'_, Waits> {
    self.waits.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn watch(&self, tells: &watch::Sender<()>) {
    let mut waits = self.lock();
    let mut last = Look::now();
    while !waits.is_over {
      let now = Look::now();
      let was_moved = last.was_moved(&now);
      last = now;
      if was_moved {
        // It would be up to five minutes old.
        jiff::tz::reset_system_time_zone_cache();
      }
      let is_due = waits.wakes_at.take_if(|time| *time <= last.wall).is_some();
      if is_due || was_moved {
        tells.send_replace(());
      }
      let left = waits.wakes_at.map(|time| last.wall.duration_until(time));
      let left = left.map(|left| Duration::try_from(left).unwrap_or_default().min(LOOKS));
      let woken = self.changed.wait_timeout(waits, left.unwrap_or(LOOKS));
      waits = woken.unwrap_or_else(PoisonError::into_inner).0;
    }
  }
}

struct Look {
  wall: Timestamp,
  /// It stands still while the Mac sleeps, and nobody can set it.
  own: Instant,
  zone: Option<std::path::PathBuf>,
}

impl Look {
  fn now() -> Self {
    Self {
      wall: Timestamp::now(),
      own: Instant::now(),
      zone: fs::read_link(ZONE).ok(),
    }
  }

  fn was_moved(&self, now: &Self) -> bool {
    let wall = self.wall.duration_until(now.wall);
    let own = now.own.duration_since(self.own);
    let apart = wall.as_nanos() - own.as_nanos().cast_signed();
    apart.unsigned_abs() > ALIKE.as_nanos() || self.zone != now.zone
  }
}

#[cfg(test)]
mod tests {
  use jiff::SignedDuration;
  use tokio::time::timeout;

  use super::*;

  const SOON: Duration = Duration::from_secs(30);

  #[tokio::test]
  async fn later_the_clock_of_a_mac_wakes_at_a_time() {
    let clock = MacClock::default();
    let mut news = clock.follow();
    let begun = Instant::now();
    let soon = clock.now().timestamp() + SignedDuration::from_millis(300);
    clock.wakes_at(soon);
    timeout(SOON, news.changed()).await.expect("it wakes").unwrap();
    assert!(begun.elapsed() >= Duration::from_millis(250));
    assert!(clock.now().timestamp() >= soon);

    // What is over wakes at once, as after a sleep.
    clock.wakes_at(clock.now().timestamp() - SignedDuration::from_hours(1));
    timeout(SOON, news.changed()).await.expect("it wakes").unwrap();

    clock.wakes_at(Timestamp::MAX);
    let shared = Arc::downgrade(&clock.watcher.get().unwrap().as_ref().unwrap().0);
    assert!(timeout(Duration::from_millis(100), news.changed()).await.is_err());
    drop(clock);
    let gone = async {
      while shared.strong_count() > 0 {
        tokio::task::yield_now().await;
      }
    };
    timeout(SOON, gone).await.expect("nothing of it is left");
  }

  #[test]
  fn later_a_mac_that_has_slept_or_was_set_is_noticed() {
    let first = Look::now();
    let later = |wall: i64, own: u64, zone: &str| Look {
      wall: first.wall + SignedDuration::from_secs(wall),
      own: first.own + Duration::from_secs(own),
      zone: Some(zone.into()),
    };
    let first_in = |zone: &str| Look {
      zone: Some(zone.into()),
      ..later(0, 0, zone)
    };
    assert!(!first_in("a").was_moved(&later(5, 5, "a")));
    assert!(first_in("a").was_moved(&later(3600, 5, "a")), "it has slept");
    assert!(first_in("a").was_moved(&later(-60, 5, "a")), "it was set back");
    assert!(first_in("a").was_moved(&later(5, 5, "b")), "it is in another zone");
  }
}
