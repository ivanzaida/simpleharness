use std::io::{self, Write};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::Duration;

use tokio::sync::oneshot;
use tokio::time::timeout;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotTyped {
  Gone,
  Ended,
  TakenOver(Reached),
  /// To the background, where no agent types.
  Moved(Reached),
  NotTaken(Reached),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reached {
  Nothing,
  Beginning,
  /// Its last key was on its way, and nobody can call that back or say whether it got there.
  MaybeAll,
}

enum Typed {
  Bytes(Vec<u8>),
  ByAgent(Arc<Call>, oneshot::Sender<Result<(), NotTyped>>),
}

struct Call {
  codes: Vec<String>,
  /// How it was when it was typed.
  before: Withdrawn,
  agents: Arc<Mutex<Agents>>,
  passes: Mutex<Passes>,
}

/// How often. What an agent has typed before the last time is not typed any more, also once the person lets agents type again.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Withdrawn {
  taken_over: u64,
  moved: u64,
}

#[derive(Default)]
struct Agents {
  withdrawn: Withdrawn,
  is_in_background: bool,
}

#[derive(Default)]
struct Passes {
  /// How many of the codes are written, with the one that is being written.
  given: usize,
  is_taken_back: bool,
}

/// Dropping it takes back what is not typed yet.
pub struct Arrives {
  call: Arc<Call>,
  arrived: oneshot::Receiver<Result<(), NotTyped>>,
}

pub(super) struct Keyboard {
  typed: mpsc::Sender<Typed>,
  agents: Arc<Mutex<Agents>>,
}

pub(super) struct Writes(mpsc::Receiver<Typed>);

pub(super) fn keyboard() -> (Keyboard, Writes) {
  let (sends, typed) = mpsc::channel();
  let keyboard = Keyboard {
    typed: sends,
    agents: Arc::default(),
  };
  (keyboard, Writes(typed))
}

impl Keyboard {
  pub fn types(&self, text: String) {
    // Without the other end the console is gone.
    let _ = self.typed.send(Typed::Bytes(text.into_bytes()));
  }

  pub fn types_for_agent(&self, codes: Vec<String>) -> Result<Arrives, NotTyped> {
    let before = {
      let agents = locked(&self.agents);
      if agents.is_in_background {
        return Err(NotTyped::Moved(Reached::Nothing));
      }
      agents.withdrawn
    };
    let call = Arc::new(Call {
      codes,
      before,
      agents: self.agents.clone(),
      passes: Mutex::default(),
    });
    let (arrives, arrived) = oneshot::channel();
    let _ = self.typed.send(Typed::ByAgent(call.clone(), arrives));
    Ok(Arrives { call, arrived })
  }

  pub fn is_taken_over(&self) {
    locked(&self.agents).withdrawn.taken_over += 1;
  }

  pub fn goes_to_background(&self) {
    let mut agents = locked(&self.agents);
    agents.is_in_background = true;
    agents.withdrawn.moved += 1;
  }

  pub fn is_back(&self) {
    locked(&self.agents).is_in_background = false;
  }
}

impl Call {
  fn withdrawn(&self) -> Withdrawn {
    locked(&self.agents).withdrawn
  }

  fn passes<T>(&self, does: impl FnOnce(&mut Passes) -> T) -> T {
    does(&mut locked(&self.passes))
  }

  /// Nothing more of it is typed after this.
  fn takes_back(&self) -> NotTyped {
    let given = self.passes(|passes| {
      passes.is_taken_back = true;
      passes.given
    });
    let reached = match given {
      0 => Reached::Nothing,
      given if given < self.codes.len() => Reached::Beginning,
      _ => Reached::MaybeAll,
    };
    let now = self.withdrawn();
    if now.taken_over != self.before.taken_over {
      NotTyped::TakenOver(reached)
    } else if now.moved != self.before.moved {
      NotTyped::Moved(reached)
    } else {
      NotTyped::NotTaken(reached)
    }
  }

  /// One by one, for a program that reads nothing can hold up each of them, and the person takes over meanwhile.
  fn write(&self, input: &mut impl Write) -> io::Result<Result<(), NotTyped>> {
    for code in &self.codes {
      let may_go = self.passes(|passes| {
        let may_go = !passes.is_taken_back && self.withdrawn() == self.before;
        passes.given += usize::from(may_go);
        may_go
      });
      if !may_go {
        return Ok(Err(self.takes_back()));
      }
      input.write_all(code.as_bytes())?;
    }
    Ok(Ok(()))
  }
}

impl Arrives {
  pub async fn within(mut self, limit: Duration) -> Result<(), NotTyped> {
    match timeout(limit, &mut self.arrived).await {
      Ok(Ok(arrived)) => arrived,
      _ => {
        let not_typed = self.call.takes_back();
        // It can have come in just before that.
        self.arrived.try_recv().unwrap_or(Err(not_typed))
      }
    }
  }
}

impl Drop for Arrives {
  fn drop(&mut self) {
    self.call.takes_back();
  }
}

impl Writes {
  pub fn write(&self, mut input: impl Write) {
    for typed in &self.0 {
      let written = match typed {
        Typed::Bytes(bytes) => input.write_all(&bytes),
        Typed::ByAgent(call, arrives) => {
          let (told, written) = match call.write(&mut input) {
            Ok(told) => (told, Ok(())),
            Err(error) => (Err(call.takes_back()), Err(error)),
          };
          let _ = arrives.send(told);
          written
        }
      };
      if let Err(error) = written {
        tracing::debug!(%error, "nothing can be typed into a terminal any more");
        return;
      }
    }
  }
}

fn locked<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
  what.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
  use std::thread;

  use super::*;

  const LONG: Duration = Duration::from_secs(60);
  /// For what cannot come, for the writer stands still.
  const SHORT: Duration = Duration::from_millis(1);

  /// Takes something only when it is let, and says each time that it waits for that.
  struct Stalls {
    waits: mpsc::Sender<()>,
    goes_on: mpsc::Receiver<()>,
    written: Arc<Mutex<Vec<u8>>>,
  }

  impl Write for Stalls {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
      self.waits.send(()).unwrap();
      self.goes_on.recv().map_err(io::Error::other)?;
      self.written.lock().unwrap().extend(bytes);
      Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
      Ok(())
    }
  }

  struct Stalled {
    keyboard: Keyboard,
    is_waiting: mpsc::Receiver<()>,
    goes: mpsc::Sender<()>,
    written: Arc<Mutex<Vec<u8>>>,
  }

  impl Stalled {
    fn new() -> Self {
      let (keyboard, writes) = keyboard();
      let (waits, is_waiting) = mpsc::channel();
      let (goes, goes_on) = mpsc::channel();
      let written = Arc::new(Mutex::new(Vec::new()));
      let input = Stalls {
        waits,
        goes_on,
        written: written.clone(),
      };
      thread::spawn(move || writes.write(input));
      Self {
        keyboard,
        is_waiting,
        goes,
        written,
      }
    }

    fn pastes(&self) {
      self.keyboard.types("-".into());
      self.is_waiting.recv().unwrap();
    }

    fn agent(&self, text: &str) -> Arrives {
      let typed = self.keyboard.types_for_agent(text.chars().map(String::from).collect());
      typed.ok().unwrap()
    }

    /// The next one is waiting after it.
    fn takes_one(&self) {
      self.goes.send(()).unwrap();
      self.is_waiting.recv().unwrap();
    }

    fn written(&self) -> String {
      self.keyboard.types("|".into());
      self.takes_one();
      self.goes.send(()).unwrap();
      self.pastes();
      String::from_utf8(self.written.lock().unwrap().clone()).unwrap()
    }
  }

  #[tokio::test]
  async fn terminal_types_nothing_of_an_agent_once_the_person_has_taken_over() {
    let stalled = Stalled::new();
    stalled.pastes();
    let waiting = stalled.agent("never");
    stalled.keyboard.is_taken_over();
    // It was given back by then, and this is asked for anew.
    let begun = stalled.agent("abc");
    stalled.takes_one();
    let nothing = Err(NotTyped::TakenOver(Reached::Nothing));
    assert_eq!(waiting.within(LONG).await, nothing);
    stalled.keyboard.is_taken_over();
    stalled.goes.send(()).unwrap();
    assert_eq!(begun.within(LONG).await, Err(NotTyped::TakenOver(Reached::Beginning)));

    stalled.pastes();
    drop(stalled.agent("taken back"));
    let whole = stalled.agent("!");
    stalled.takes_one();
    stalled.goes.send(()).unwrap();
    assert_eq!(whole.within(LONG).await, Ok(()));
    stalled.pastes();
    assert_eq!(stalled.written(), "-a-!-|");

    let lost = stalled.agent("x");
    drop(stalled.goes);
    assert_eq!(lost.within(LONG).await, Err(NotTyped::NotTaken(Reached::Nothing)));
  }

  #[tokio::test]
  async fn terminal_that_takes_no_keys_says_what_can_have_reached_it() {
    let nothing: fn(&Keyboard) = |_| {};
    for (happens, told) in [
      (nothing, NotTyped::NotTaken as fn(Reached) -> NotTyped),
      (Keyboard::is_taken_over, NotTyped::TakenOver),
      (Keyboard::goes_to_background, NotTyped::Moved),
    ] {
      for (taken, reached, written) in [
        (None, Reached::Nothing, "-|"),
        (Some(0), Reached::Beginning, "-y|"),
        (Some(1), Reached::MaybeAll, "-y\r|"),
      ] {
        let stalled = Stalled::new();
        stalled.pastes();
        let arrives = stalled.agent("y\r");
        if let Some(taken) = taken {
          (0..=taken).for_each(|_| stalled.takes_one());
        }
        happens(&stalled.keyboard);
        assert_eq!(arrives.within(SHORT).await, Err(told(reached)));
        assert_eq!(stalled.written(), written, "{reached:?}");
      }
    }
  }

  #[tokio::test]
  async fn terminal_takes_no_key_of_an_agent_to_the_background() {
    let stalled = Stalled::new();
    stalled.pastes();
    let waiting = stalled.agent("no\r");
    stalled.keyboard.goes_to_background();
    let refused = stalled.keyboard.types_for_agent(vec!["\r".into()]).err();
    assert_eq!(refused, Some(NotTyped::Moved(Reached::Nothing)));
    stalled.keyboard.types("m".into());
    stalled.keyboard.is_back();
    // Only what is typed from now on.
    let again = stalled.agent("!");
    stalled.takes_one();
    assert_eq!(waiting.within(LONG).await, Err(NotTyped::Moved(Reached::Nothing)));
    stalled.takes_one();
    stalled.goes.send(()).unwrap();
    assert_eq!(again.within(LONG).await, Ok(()));
    stalled.pastes();
    assert_eq!(stalled.written(), "-m!-|");
  }
}
