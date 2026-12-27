use std::mem;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lurq::core::{Effect, ElementRef, RectObserver, Signal};
use tokio::sync::Notify;

/// lurq tells the readers of a signal of every write, also of one that changes nothing.
pub fn set<T: PartialEq + Send + Sync + 'static>(signal: &Signal<T>, value: T) {
  if signal.with_untracked(|before| *before != value) {
    signal.set(value);
  }
}

/// Elements that are watched together hold each other in what they are told by, and would never go if they kept that themselves.
#[derive(Default)]
pub struct Watching(Mutex<Vec<RectObserver>>);

impl Watching {
  pub fn watches_only<'e>(
    &self,
    elements: impl IntoIterator<Item = &'e ElementRef>,
    measures: impl Fn() + Send + Sync + 'static,
  ) {
    let measures = Arc::new(measures);
    let watching = elements.into_iter().map(|element| {
      let measures = measures.clone();
      element.add_rect_observer_before_paint(move |_| measures())
    });
    *self.0.lock().unwrap_or_else(PoisonError::into_inner) = watching.collect();
  }
}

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

/// For what several threads change. Whoever reads a signal, changes what was in it and writes it again loses what another
/// thread has written meanwhile.
pub struct Truth<T, S> {
  kept: Mutex<Kept<T>>,
  says: Box<dyn Fn(&T) -> S + Send + Sync>,
  show: Box<dyn Fn(S) + Send + Sync>,
}

struct Kept<T> {
  value: T,
  version: u64,
  is_shown: bool,
}

impl<T, S> Truth<T, S> {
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

  /// The signals are written without the lock, for their readers may call this again. For such a reader, and while another
  /// thread writes them, they have the change only after this has returned.
  pub fn change<R>(&self, change: impl FnOnce(&mut T) -> R) -> R {
    let mut kept = self.lock();
    let answer = change(&mut kept.value);
    kept.version += 1;
    if kept.is_shown {
      return answer;
    }
    loop {
      let (version, says) = (kept.version, (self.says)(&kept.value));
      kept.is_shown = true;
      drop(kept);
      let showing = Showing(self);
      (self.show)(says);
      mem::forget(showing);
      kept = self.lock();
      kept.is_shown = false;
      if kept.version == version {
        return answer;
      }
    }
  }

  /// `look` must not ask for the same again: it is locked meanwhile.
  pub fn look<R>(&self, look: impl FnOnce(&T) -> R) -> R {
    look(&self.lock().value)
  }

  fn lock(&self) -> MutexGuard<'_, Kept<T>> {
    self.kept.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

/// Is dropped only when a reader panics. Else nothing would be shown any more.
struct Showing<'t, T, S>(&'t Truth<T, S>);

impl<T, S> Drop for Showing<'_, T, S> {
  fn drop(&mut self) {
    self.0.lock().is_shown = false;
  }
}
