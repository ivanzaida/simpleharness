use std::future::pending;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::sleep;

/// Most commands are over by then. A script of Codex may still run several of them while the message waits for its end.
const MOMENT: Duration = Duration::from_millis(500);

#[derive(Clone)]
pub struct Steering {
  turn: u64,
  /// Only once, or a message would wait that long for each of the calls that an API makes one after the other.
  moment_is_used: Arc<AtomicBool>,
}

impl Steering {
  pub fn of(turn: u64) -> Self {
    Self {
      turn,
      moment_is_used: Arc::default(),
    }
  }

  pub fn turn(&self) -> u64 {
    self.turn
  }
}

#[derive(Clone, Default)]
pub struct Steered(Option<watch::Receiver<Option<Steering>>>);

impl Steered {
  pub fn hearing(steering: watch::Receiver<Option<Steering>>) -> Self {
    Self(Some(steering))
  }

  /// Gives the turn in which the person has steered.
  pub async fn lets_go(self) -> u64 {
    if let Some(mut steering) = self.0
      && let Ok(steering) = steering.wait_for(Option::is_some).await
      && let Some(steering) = &*steering
    {
      return steering.turn;
    }
    pending().await
  }

  /// As [`Self::lets_go`], but one that begins while a message waits already may be over in a moment.
  pub async fn lets_go_of_command(self) -> u64 {
    let now = self.0.as_ref().and_then(|steering| steering.borrow().clone());
    if let Some(now) = now
      && !now.moment_is_used.load(Ordering::Relaxed)
    {
      sleep(MOMENT).await;
      now.moment_is_used.store(true, Ordering::Relaxed);
    }
    self.lets_go().await
  }
}

#[cfg(test)]
mod tests {
  use futures_util::FutureExt;
  use tokio::time::timeout;

  use super::*;

  #[tokio::test]
  async fn steered_lets_go_at_once_but_gives_a_moment_to_one_command_that_begins_later() {
    let (tells, waits) = watch::channel(None);
    let steered = Steered::hearing(waits);
    let mut before = Box::pin(steered.clone().lets_go_of_command());
    assert!(before.as_mut().now_or_never().is_none());
    tells.send_replace(Some(Steering::of(7)));
    assert_eq!(before.as_mut().now_or_never(), Some(7));
    assert_eq!(steered.clone().lets_go().now_or_never(), Some(7));

    let quick = timeout(MOMENT / 10, steered.clone().lets_go_of_command());
    assert!(quick.await.is_err(), "it is over before");
    let long = timeout(MOMENT * 10, steered.clone().lets_go_of_command());
    assert_eq!(long.await, Ok(7));
    let next = steered.clone().lets_go_of_command();
    assert_eq!(next.now_or_never(), Some(7), "the moment is used up");

    tells.send_replace(Some(Steering::of(8)));
    let mut later = Box::pin(steered.clone().lets_go_of_command());
    assert!(later.as_mut().now_or_never().is_none());
    tells.send_replace(None);
    let has_it = timeout(MOMENT * 3 / 2, &mut later).await;
    assert!(has_it.is_err(), "the agent has the message");
    tells.send_replace(Some(Steering::of(9)));
    assert_eq!(later.as_mut().now_or_never(), Some(9));

    drop(tells);
    let (_, waits) = watch::channel(None);
    for nobody in [Steered::default(), Steered::hearing(waits)] {
      assert!(nobody.lets_go_of_command().now_or_never().is_none());
    }
  }
}
