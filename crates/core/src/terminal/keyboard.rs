use std::io::{self, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;

use tokio::sync::oneshot;

/// Whoever drops it takes back what is not typed yet.
pub type Arrives = oneshot::Receiver<Result<(), NotTyped>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotTyped {
  Gone,
  Ended,
  TakenOver,
  TakenOverMeanwhile,
  /// Nothing or only the beginning is there.
  NotTaken,
}

enum Typed {
  Bytes(Vec<u8>),
  ByAgent {
    codes: Vec<String>,
    taken_over: u64,
    arrived: oneshot::Sender<Result<(), NotTyped>>,
  },
}

pub(super) struct Keyboard {
  typed: mpsc::Sender<Typed>,
  /// How often. What an agent has typed before the last time is not typed any more, also once it was given back.
  taken_over: Arc<AtomicU64>,
}

pub(super) struct Writes {
  typed: mpsc::Receiver<Typed>,
  taken_over: Arc<AtomicU64>,
}

pub(super) fn keyboard() -> (Keyboard, Writes) {
  let (sends, typed) = mpsc::channel();
  let taken_over = Arc::new(AtomicU64::new(0));
  let keyboard = Keyboard {
    typed: sends,
    taken_over: taken_over.clone(),
  };
  (keyboard, Writes { typed, taken_over })
}

impl Keyboard {
  pub fn types(&self, text: String) {
    // Without the other end the console is gone.
    let _ = self.typed.send(Typed::Bytes(text.into_bytes()));
  }

  pub fn types_for_agent(&self, codes: Vec<String>) -> Arrives {
    let (arrived, arrives) = oneshot::channel();
    let _ = self.typed.send(Typed::ByAgent {
      codes,
      taken_over: self.taken_over.load(Ordering::SeqCst),
      arrived,
    });
    arrives
  }

  pub fn is_taken_over(&self) {
    self.taken_over.fetch_add(1, Ordering::SeqCst);
  }
}

impl Writes {
  pub fn write(&self, mut input: impl Write) {
    for typed in &self.typed {
      let written = match typed {
        Typed::Bytes(bytes) => input.write_all(&bytes),
        Typed::ByAgent {
          codes,
          taken_over,
          mut arrived,
        } => {
          let written = self.write_for_agent(&mut input, &codes, taken_over, &mut arrived);
          let (told, written) = match written {
            Ok(told) => (told, Ok(())),
            Err(error) => (Err(NotTyped::NotTaken), Err(error)),
          };
          let _ = arrived.send(told);
          written
        }
      };
      if let Err(error) = written {
        tracing::debug!(%error, "nothing can be typed into a terminal any more");
        return;
      }
    }
  }

  /// One by one, for a program that reads nothing can hold up each of them, and the person takes over meanwhile.
  fn write_for_agent(
    &self,
    input: &mut impl Write,
    codes: &[String],
    taken_over: u64,
    arrived: &mut oneshot::Sender<Result<(), NotTyped>>,
  ) -> io::Result<Result<(), NotTyped>> {
    for (number, code) in codes.iter().enumerate() {
      if self.taken_over.load(Ordering::SeqCst) != taken_over {
        return Ok(Err(match number {
          0 => NotTyped::TakenOver,
          _ => NotTyped::TakenOverMeanwhile,
        }));
      }
      if arrived.is_closed() {
        return Ok(Err(NotTyped::NotTaken));
      }
      input.write_all(code.as_bytes())?;
    }
    Ok(Ok(()))
  }
}

#[cfg(test)]
mod tests {
  use std::sync::Mutex;
  use std::thread;

  use super::*;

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

  fn codes(text: &str) -> Vec<String> {
    text.chars().map(String::from).collect()
  }

  #[test]
  fn terminal_types_nothing_of_an_agent_once_the_person_has_taken_over() {
    let (keyboard, writes) = keyboard();
    let (waits, is_waiting) = mpsc::channel();
    let (goes, goes_on) = mpsc::channel();
    let written = Arc::new(Mutex::new(Vec::new()));
    let input = Stalls {
      waits,
      goes_on,
      written: written.clone(),
    };
    let writer = thread::spawn(move || writes.write(input));

    keyboard.types("long paste ".into());
    is_waiting.recv().unwrap();
    let waiting = keyboard.types_for_agent(codes("never"));
    keyboard.is_taken_over();
    // It was given back by then, and this is asked for anew.
    let begun = keyboard.types_for_agent(codes("abc"));
    goes.send(()).unwrap();
    assert_eq!(waiting.blocking_recv(), Ok(Err(NotTyped::TakenOver)));

    is_waiting.recv().unwrap();
    keyboard.is_taken_over();
    goes.send(()).unwrap();
    assert_eq!(begun.blocking_recv(), Ok(Err(NotTyped::TakenOverMeanwhile)));

    keyboard.types("-".into());
    is_waiting.recv().unwrap();
    drop(keyboard.types_for_agent(codes("taken back")));
    let whole = keyboard.types_for_agent(codes("!"));
    goes.send(()).unwrap();
    is_waiting.recv().unwrap();
    goes.send(()).unwrap();
    assert_eq!(whole.blocking_recv(), Ok(Ok(())));
    assert_eq!(written.lock().unwrap().as_slice(), b"long paste a-!");

    let lost = keyboard.types_for_agent(codes("x"));
    drop(goes);
    assert_eq!(lost.blocking_recv(), Ok(Err(NotTyped::NotTaken)));
    writer.join().unwrap();
    assert!(keyboard.types_for_agent(codes("x")).blocking_recv().is_err());
  }
}
