use lurq::core::Signal;
use simpleharness_link::messages::{Ask, Refusal, Reply};

use crate::desk::Desk;

#[derive(Clone)]
pub struct Errand(Signal<State>);

#[derive(Clone, PartialEq)]
enum State {
  Idle,
  Busy,
  Refused(Refusal),
}

impl Default for Errand {
  fn default() -> Self {
    Self(Signal::new(State::Idle))
  }
}

impl Errand {
  pub fn is_busy(&self) -> bool {
    self.0.with(|state| *state == State::Busy)
  }

  pub fn refused(&self) -> Option<Refusal> {
    match self.0.get() {
      State::Refused(refusal) => Some(refusal),
      State::Idle | State::Busy => None,
    }
  }

  /// Does nothing while the one before is on its way. `then` also runs when the dialog that asked was closed long ago.
  /// In `then` the errand is still busy, so it cannot ask again: what takes several questions is one `run`.
  pub fn ask(&self, desk: &Desk, ask: Ask, then: impl FnOnce(Reply) + Send + 'static) {
    let known = desk.known.clone();
    self.run(desk, async move { known.ask(ask).await }, then);
  }

  pub fn run<T: Send + 'static>(
    &self,
    desk: &Desk,
    errand: impl Future<Output = Result<T, Refusal>> + Send + 'static,
    then: impl FnOnce(T) + Send + 'static,
  ) {
    if self.0.with_untracked(|state| *state == State::Busy) {
      return;
    }
    self.0.set(State::Busy);
    let state = self.0.clone();
    desk.spawn(async move {
      let end = match errand.await {
        Ok(done) => {
          then(done);
          State::Idle
        }
        Err(refusal) => State::Refused(refusal),
      };
      state.set(end);
    });
  }

  pub fn forget(&self) {
    if self.0.with_untracked(|state| matches!(state, State::Refused(_))) {
      self.0.set(State::Idle);
    }
  }
}
