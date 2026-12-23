//! Something that a press asks of the runner: until it is answered the button is busy, and what the runner refuses stands
//! where the button is.

use lurq::core::Signal;
use simpleharness_link::messages::{Ask, Refusal, Reply};

use crate::desk::Desk;

/// Made in `create`, one for each button or for several of which only one can be pressed at a time.
#[derive(Clone)]
pub struct Errand(Signal<State>);

/// One signal for all of it: a button that is free again, with nothing said yet, would look as if all had gone well.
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
  /// Whether it is on its way. Reads a signal.
  pub fn is_busy(&self) -> bool {
    self.0.with(|state| *state == State::Busy)
  }

  /// Why the last one was refused. Reads a signal.
  pub fn refused(&self) -> Option<Refusal> {
    match self.0.get() {
      State::Refused(refusal) => Some(refusal),
      State::Idle | State::Busy => None,
    }
  }

  /// Asks, and does something with the answer. Nothing happens while the one before is on its way.
  ///
  /// `then` also runs when the dialog that asked was closed long ago. It is still on its way then, so it cannot begin
  /// this errand again: what takes several questions is one `run`.
  pub fn ask(&self, desk: &Desk, ask: Ask, then: impl FnOnce(Reply) + Send + 'static) {
    let known = desk.known.clone();
    self.run(desk, async move { known.ask(ask).await }, then);
  }

  /// The same for something that takes more than one question.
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

  /// Takes a refusal away, such as when the person changes what was refused.
  pub fn forget(&self) {
    if self.0.with_untracked(|state| matches!(state, State::Refused(_))) {
      self.0.set(State::Idle);
    }
  }
}
