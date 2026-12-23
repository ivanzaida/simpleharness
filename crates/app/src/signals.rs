//! A signal of lurq tells its readers of every write, also of one that changes nothing. And what it shows can be changed by
//! two threads at once: news of the runner come on another one than what the person does.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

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

/// Something that more than one thread changes, with the signals that show it. To read a signal, change what was in it and
/// write it again would lose what another thread has written meanwhile.
///
/// Each change sees what the one before has left. The signals are written after it and without the lock, for whoever reads
/// them may change it again: by one thread at a time, so that they end with what was changed last.
pub struct Truth<T, S> {
  kept: Mutex<Kept<T>>,
  says: Box<dyn Fn(&T) -> S + Send + Sync>,
  show: Box<dyn Fn(S) + Send + Sync>,
}

struct Kept<T> {
  value: T,
  /// It goes up with every change.
  version: u64,
  /// Somebody is writing the signals, and looks once more when that is done.
  is_shown: bool,
}

impl<T, S> Truth<T, S> {
  /// `says` takes out of it what the signals are to have, and `show` writes them.
  pub fn new(
    value: T,
    says: impl Fn(&T) -> S + Send + Sync + 'static,
    show: impl Fn(S) + Send + Sync + 'static,
  ) -> Self {
    let kept = Kept {
      value,
      version: 0,
      is_shown: false,
    };
    Self {
      kept: Mutex::new(kept),
      says: Box::new(says),
      show: Box::new(show),
    }
  }

  /// Changes it, with nothing but what is given. Afterwards the signals have it, unless this is called by one of their
  /// readers or while another thread writes them: then they have it as soon as that one is done.
  pub fn change<R>(&self, change: impl FnOnce(&mut T) -> R) -> R {
    let mut kept = self.lock();
    let answer = change(&mut kept.value);
    kept.version += 1;
    if kept.is_shown {
      return answer;
    }
    kept.is_shown = true;
    loop {
      let (version, says) = (kept.version, (self.says)(&kept.value));
      drop(kept);
      (self.show)(says);
      kept = self.lock();
      if kept.version == version {
        kept.is_shown = false;
        return answer;
      }
    }
  }

  fn lock(&self) -> MutexGuard<'_, Kept<T>> {
    self.kept.lock().unwrap_or_else(PoisonError::into_inner)
  }
}
