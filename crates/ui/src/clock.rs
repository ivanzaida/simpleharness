//! What time it is. Whoever asks for the time, or waits, does it here or with a timer of lurq in a component: a test can
//! then set the clock and move it on.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use jiff::tz::TimeZone;
use lurq::core::Signal;
use tokio::sync::watch;

const MINUTE: u64 = 60_000;

/// What arrives in many pieces is gathered this long before it is shown: a screen shows no more pictures than that.
const GATHER: Duration = Duration::from_millis(16);

/// The clock of one window.
#[derive(Clone)]
pub struct Clock(Arc<Inner>);

struct Inner {
  time: Time,
  minute: Signal<u64>,
}

enum Time {
  Real,
  /// It stands still at this time, in this zone, until somebody moves it.
  Standing(watch::Sender<(u64, TimeZone)>),
}

impl Clock {
  pub fn real() -> Self {
    Self::with(Time::Real)
  }

  /// A clock for tests: it stands at `now`, in milliseconds since 1970, until it is moved.
  pub fn standing(now: u64, zone: TimeZone) -> Self {
    Self::with(Time::Standing(watch::Sender::new((now, zone))))
  }

  fn with(time: Time) -> Self {
    let clock = Self(Arc::new(Inner {
      time,
      minute: Signal::new(0),
    }));
    clock.0.minute.set(clock.now() / MINUTE);
    clock
  }

  /// In milliseconds since 1970.
  pub fn now(&self) -> u64 {
    match &self.0.time {
      Time::Real => {
        let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
      }
      Time::Standing(moment) => moment.borrow().0,
    }
  }

  /// The same for something that says how long ago it was: whoever reads this in `render` renders again with each minute.
  pub fn by_the_minute(&self) -> u64 {
    self.0.minute.get();
    self.now()
  }

  pub fn zone(&self) -> TimeZone {
    match &self.0.time {
      Time::Real => TimeZone::system(),
      Time::Standing(moment) => moment.borrow().1.clone(),
    }
  }

  /// Waits.
  pub async fn after(&self, time: Duration) {
    match &self.0.time {
      Time::Real => tokio::time::sleep(time).await,
      Time::Standing(moment) => {
        let mut moved = moment.subscribe();
        let until = self.now() + millis(time);
        // It ends only with its clock, which is borrowed here.
        let _ = moved.wait_for(|(now, _)| *now >= until).await;
      }
    }
  }

  /// Waits for what is on its way at this moment, so that all of it is shown at once. It is so short that it takes real
  /// time in a test as well.
  pub async fn gather(&self) {
    tokio::time::sleep(GATHER).await;
  }

  /// Keeps `by_the_minute` right for as long as it runs.
  pub async fn tick(&self) {
    loop {
      let now = self.now();
      let minute = now / MINUTE;
      if self.0.minute.with_untracked(|before| *before != minute) {
        self.0.minute.set(minute);
      }
      self.after(Duration::from_millis(MINUTE - now % MINUTE)).await;
    }
  }

  /// Sets a standing clock.
  pub fn set(&self, now: u64, zone: TimeZone) {
    if let Time::Standing(moment) = &self.0.time {
      moment.send_replace((now, zone));
    }
  }

  /// Moves a standing clock on.
  pub fn pass(&self, time: Duration) {
    if let Time::Standing(moment) = &self.0.time {
      moment.send_modify(|(now, _)| *now += millis(time));
    }
  }
}

fn millis(time: Duration) -> u64 {
  u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}
