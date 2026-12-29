use std::future::pending;
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::sleep;

/// Most commands are over by then, and one that begins while a message waits already is worth that much.
const MOMENT: Duration = Duration::from_secs(1);

/// Whether the person has steered with a message that the agent has not got yet.
#[derive(Clone, Default)]
pub struct Steered(Option<watch::Receiver<bool>>);

impl Steered {
  pub fn hearing(waits: watch::Receiver<bool>) -> Self {
    Self(Some(waits))
  }

  /// Comes back once whoever waits for something is to let go of it, and never if nobody can steer here.
  pub async fn lets_go(self) {
    if let Some(mut waits) = self.0 {
      if *waits.borrow() {
        sleep(MOMENT).await;
      }
      if waits.wait_for(|waits| *waits).await.is_ok() {
        return;
      }
    }
    pending().await
  }
}

#[cfg(test)]
mod tests {
  use futures_util::FutureExt;
  use tokio::time::timeout;

  use super::*;

  #[tokio::test]
  async fn steered_lets_go_at_once_but_gives_a_moment_to_what_begins_later() {
    let (tells, waits) = watch::channel(false);
    let steered = Steered::hearing(waits);
    let mut before = Box::pin(steered.clone().lets_go());
    assert!(before.as_mut().now_or_never().is_none());
    tells.send_replace(true);
    assert!(before.as_mut().now_or_never().is_some());

    let mut later = Box::pin(steered.clone().lets_go());
    assert!(later.as_mut().now_or_never().is_none());
    tells.send_replace(false);
    assert!(
      timeout(MOMENT * 5 / 4, &mut later).await.is_err(),
      "the agent has the message"
    );
    tells.send_replace(true);
    assert!(later.as_mut().now_or_never().is_some());

    drop(tells);
    let (_, waits) = watch::channel(false);
    for nobody in [Steered::default(), Steered::hearing(waits)] {
      assert!(nobody.lets_go().now_or_never().is_none());
    }
  }
}
