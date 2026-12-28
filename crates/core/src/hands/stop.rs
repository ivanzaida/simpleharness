use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::Trouble;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Why {
  #[error("The user pressed Esc, and that ends the call. Ask them before you go on.")]
  Esc,
  #[error("The time for this call was over before it was done.")]
  Late,
  #[error("Nobody waits for this call any more.")]
  Gone,
}

/// The one thing here that any thread may use: the hook that hears Esc, and the thread that hears the runner.
#[derive(Clone)]
pub struct Stop(Arc<Shared>);

struct Shared {
  state: Mutex<State>,
  stopped: Condvar,
}

struct State {
  why: Option<Why>,
  hidden: bool,
  interruptions: u64,
  /// `None` while the time does not count.
  until: Option<Instant>,
}

impl Stop {
  pub fn after(limit: Duration) -> Self {
    Self::at(Some(Instant::now() + limit))
  }

  pub fn never() -> Self {
    Self::at(None)
  }

  fn at(until: Option<Instant>) -> Self {
    let state = State {
      why: None,
      until,
      hidden: false,
      interruptions: 0,
    };
    Self(Arc::new(Shared {
      state: Mutex::new(state),
      stopped: Condvar::new(),
    }))
  }

  /// The first reason stays.
  pub fn now(&self, why: Why) {
    self.state().why.get_or_insert(why);
    self.0.stopped.notify_all();
  }

  pub fn check(&self) -> Result<(), Trouble> {
    self.state().check()
  }

  pub(super) fn watched(&self, watched: bool) {
    let mut state = self.state();
    state.hidden = !watched;
    if !watched {
      state.interruptions += 1;
    }
  }

  pub(super) fn view(&self) -> View {
    let state = self.state();
    View {
      stop: self.clone(),
      interruptions: (!state.hidden).then_some(state.interruptions),
    }
  }

  /// Whoever waits in another way does not hear Esc.
  pub fn wait(&self, how_long: Duration) -> Result<(), Trouble> {
    let ends = Instant::now() + how_long;
    let mut state = self.state();
    loop {
      state.check()?;
      let now = Instant::now();
      if now >= ends {
        return Ok(());
      }
      let next = state.until.map_or(ends, |until| until.min(ends));
      let waited = self.0.stopped.wait_timeout(state, next.saturating_duration_since(now));
      state = waited.unwrap_or_else(PoisonError::into_inner).0;
    }
  }

  pub(super) fn untimed<T>(&self, wait: impl FnOnce() -> T) -> T {
    let left = self
      .state()
      .until
      .take()
      .map(|until| until.saturating_duration_since(Instant::now()));
    let value = wait();
    self.state().until = left.map(|left| Instant::now() + left);
    value
  }

  fn state(&self) -> MutexGuard<'_, State> {
    self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

// A control found before the sign went away may be stale even if the sign is back.
#[derive(Clone)]
pub(super) struct View {
  stop: Stop,
  interruptions: Option<u64>,
}

impl View {
  pub(super) fn check(&self) -> Result<(), Trouble> {
    let mut state = self.stop.state();
    state.check()?;
    if state.hidden || Some(state.interruptions) != self.interruptions {
      return Err(Trouble::Changed);
    }
    Ok(())
  }
}

impl State {
  fn check(&mut self) -> Result<(), Trouble> {
    if self.until.is_some_and(|until| Instant::now() >= until) {
      self.why.get_or_insert(Why::Late);
    }
    self.why.map_or(Ok(()), |why| Err(Trouble::Stopped(why)))
  }
}

#[cfg(test)]
mod tests {
  use std::thread;

  use super::*;

  const LONG: Duration = Duration::from_secs(60);
  const SHORT: Duration = Duration::from_millis(20);

  #[test]
  fn hands_stop_a_wait_at_once() {
    let stop = Stop::after(LONG);
    let hook = stop.clone();
    let began = Instant::now();
    let hears_esc = thread::spawn(move || hook.now(Why::Esc));
    assert_eq!(stop.wait(LONG), Err(Trouble::Stopped(Why::Esc)));
    hears_esc.join().unwrap();
    assert!(began.elapsed() < LONG / 2);
    stop.now(Why::Gone);
    assert_eq!(stop.check(), Err(Trouble::Stopped(Why::Esc)));
  }

  #[test]
  fn hands_end_a_wait_when_the_time_is_over() {
    assert_eq!(Stop::after(SHORT).wait(LONG), Err(Trouble::Stopped(Why::Late)));
    assert_eq!(Stop::after(LONG).wait(SHORT), Ok(()));
  }

  #[test]
  fn hands_do_not_count_the_time_of_a_question() {
    let stop = Stop::after(SHORT * 5);
    stop.untimed(|| {
      thread::sleep(SHORT * 10);
      assert_eq!(stop.check(), Ok(()));
    });
    assert_eq!(stop.check(), Ok(()));
    assert_eq!(stop.wait(LONG), Err(Trouble::Stopped(Why::Late)));
  }
}
