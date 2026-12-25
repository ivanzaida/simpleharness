use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::thread;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp, ZonedDateTime};
use simpleharness_core::clock::Clock;
use simpleharness_core::clock::windows::WindowsClock;
use tokio::sync::watch;

const LOOKS: Duration = Duration::from_millis(200);

/// Goes ahead of the one of Windows by the minutes in a file, for else whoever tries a message for tomorrow waits until then.
pub struct AheadClock {
  own: Arc<WindowsClock>,
  minutes: Arc<AtomicI64>,
}

impl AheadClock {
  pub fn begin(file: PathBuf) -> Self {
    let clock = Self {
      own: Arc::default(),
      minutes: Arc::new(AtomicI64::new(ahead(&file))),
    };
    let (own, minutes) = (clock.own.clone(), clock.minutes.clone());
    thread::spawn(move || {
      loop {
        thread::sleep(LOOKS);
        let now = ahead(&file);
        if minutes.swap(now, Ordering::Relaxed) != now {
          // It is over, so whoever follows looks again at once.
          own.wakes_at(own.now().timestamp());
        }
      }
    });
    clock
  }

  fn ahead(&self) -> SignedDuration {
    SignedDuration::from_mins(self.minutes.load(Ordering::Relaxed))
  }
}

fn ahead(file: &PathBuf) -> i64 {
  let text = fs::read_to_string(file).unwrap_or_default();
  text.trim().parse().unwrap_or_default()
}

impl Clock for AheadClock {
  fn now(&self) -> ZonedDateTime {
    self.own.now() + self.ahead()
  }

  fn follow(&self) -> watch::Receiver<()> {
    self.own.follow()
  }

  fn wakes_at(&self, time: Timestamp) {
    self.own.wakes_at(time - self.ahead());
  }
}
