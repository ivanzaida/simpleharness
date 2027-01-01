use std::time::Duration;

use tokio::sync::watch;
use tokio::time::{Instant, sleep};

/// It stands still while a person is asked.
pub struct Clock(watch::Sender<Time>);

#[derive(Clone, Copy)]
struct Time {
  before: Duration,
  /// `None` while it stands still.
  since: Option<Instant>,
}

impl Clock {
  pub fn start() -> Self {
    Self(watch::Sender::new(Time {
      before: Duration::ZERO,
      since: Some(Instant::now()),
    }))
  }

  pub fn now(&self) -> Duration {
    let time = *self.0.borrow();
    time.before + time.since.map_or(Duration::ZERO, |since| since.elapsed())
  }

  /// It goes on when what this gives is dropped.
  pub fn stop(&self) -> Stopped<'_> {
    let before = self.now();
    self.0.send_replace(Time { before, since: None });
    Stopped(self)
  }

  pub async fn reaches(&self, at: Duration) {
    let mut time = self.0.subscribe();
    loop {
      let runs = time.borrow_and_update().since.is_some();
      let left = at.saturating_sub(self.now());
      if left.is_zero() {
        return;
      }
      tokio::select! {
        _ = time.changed() => {}
        () = sleep(left), if runs => {}
      }
    }
  }
}

pub struct Stopped<'a>(&'a Clock);

impl Drop for Stopped<'_> {
  fn drop(&mut self) {
    self.0.0.send_modify(|time| time.since = Some(Instant::now()));
  }
}

#[cfg(test)]
mod tests {
  use tokio::time::timeout;

  use super::*;

  #[tokio::test]
  async fn web_clock_stands_still_while_somebody_is_asked() {
    let clock = Clock::start();
    let stopped = clock.stop();
    let (now, begun) = (clock.now(), Instant::now());
    let soon = now + Duration::from_millis(20);
    let stands_still = Duration::from_millis(200);
    let waits = timeout(stands_still, clock.reaches(soon)).await;
    assert!(waits.is_err());
    assert_eq!(clock.now(), now);
    drop(stopped);
    timeout(Duration::from_secs(20), clock.reaches(soon))
      .await
      .expect("it goes on");
    let passed = clock.now() - now;
    assert!(passed >= soon - now && passed <= begun.elapsed() - stands_still);
  }
}
