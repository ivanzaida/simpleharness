use std::io::{self, BufRead};
use std::thread;

use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use windows_sys::Win32::System::Console::{FlushConsoleInputBuffer, GetStdHandle, STD_INPUT_HANDLE};

pub struct Keyboard(UnboundedReceiver<String>);

impl Keyboard {
  pub fn listen() -> Self {
    // What waits in the console already could arrive only behind the first question, and would be its answer.
    // SAFETY: it only fails if the input is no console or there is none.
    unsafe { FlushConsoleInputBuffer(GetStdHandle(STD_INPUT_HANDLE)) };
    let (sender, lines) = unbounded_channel();
    // One of tokio's threads would have to be waited for at the end.
    thread::spawn(move || {
      for line in io::stdin().lock().lines().map_while(Result::ok) {
        if sender.send(line.trim().to_owned()).is_err() {
          break;
        }
      }
    });
    Self(lines)
  }

  /// `None` if nobody is there.
  pub async fn ask(&mut self, question: &str) -> Option<String> {
    // Before the question is on the screen, for an answer can come right behind it.
    while self.0.try_recv().is_ok() {}
    println!("{question}");
    self.0.recv().await
  }
}

#[cfg(test)]
mod tests {
  use std::pin::pin;

  use futures_util::poll;

  use super::*;

  #[tokio::test]
  async fn prove_computer_takes_only_what_comes_after_the_question_as_its_answer() {
    let (keys, lines) = unbounded_channel();
    let mut keyboard = Keyboard(lines);
    for number in 0..3 {
      keys.send("too early".to_owned()).unwrap();
      keys.send(String::new()).unwrap();
      let mut asked = pin!(keyboard.ask("Which one?"));
      assert!(poll!(asked.as_mut()).is_pending());
      keys.send(number.to_string()).unwrap();
      keys.send("one too many".to_owned()).unwrap();
      assert_eq!(asked.await, Some(number.to_string()));
    }
    drop(keys);
    assert_eq!(keyboard.ask("Is anybody there?").await, None);
  }
}
