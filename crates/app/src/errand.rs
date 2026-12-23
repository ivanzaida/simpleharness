//! Something that a press asks of the runner: until it is answered the button is busy, and what the runner refuses stands
//! where the button is.

use lurq::core::Signal;
use simpleharness_link::messages::{Ask, Refusal, Reply};

use crate::desk::Desk;
use crate::signals::set;

/// Made in `create`, one for each button or for several of which only one can be pressed at a time.
#[derive(Clone)]
pub struct Errand {
  busy: Signal<bool>,
  refused: Signal<Option<Refusal>>,
}

impl Default for Errand {
  fn default() -> Self {
    Self {
      busy: Signal::new(false),
      refused: Signal::new(None),
    }
  }
}

impl Errand {
  /// Whether it is on its way. Reads a signal.
  pub fn is_busy(&self) -> bool {
    self.busy.get()
  }

  /// Why the last one was refused. Reads a signal.
  pub fn refused(&self) -> Option<Refusal> {
    self.refused.get()
  }

  /// Asks, and does something with the answer. Nothing happens while the one before is on its way.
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
    if self.busy.get_untracked() {
      return;
    }
    self.busy.set(true);
    self.forget();
    let Self { busy, refused } = self.clone();
    desk.spawn(async move {
      let done = errand.await;
      busy.set(false);
      match done {
        Ok(done) => then(done),
        Err(refusal) => refused.set(Some(refusal)),
      }
    });
  }

  /// Takes a refusal away, such as when the person changes what was refused.
  pub fn forget(&self) {
    set(&self.refused, None);
  }
}
