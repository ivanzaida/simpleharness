//! A signal of lurq tells its readers of every write, also of one that changes nothing.

use std::sync::Arc;

use lurq::core::{Effect, Signal};
use tokio::sync::Notify;

/// Writes a value unless it is there already.
pub fn set<T: PartialEq + Send + Sync + 'static>(signal: &Signal<T>, value: T) {
  if signal.with_untracked(|before| *before != value) {
    signal.set(value);
  }
}

/// Waits until a signal has a value that this holds for.
pub async fn until<T: Send + Sync + 'static>(signal: &Signal<T>, holds: impl Fn(&T) -> bool + Send + Sync + 'static) {
  let seen = Arc::new(Notify::new());
  let watching = {
    let (signal, seen) = (signal.clone(), seen.clone());
    Effect::new(move || {
      if signal.with(&holds) {
        seen.notify_one();
      }
    })
  };
  seen.notified().await;
  drop(watching);
}
