use std::io::{self, BufRead, Write};
use std::process;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use simpleharness_link::on_screen::{Order, Said};

use super::inbox::{Inbox, Word};

/// A thread that hangs must not leave its windows on the screen of a person whose agent has gone.
const FAREWELL: Duration = Duration::from_secs(2);

pub fn listen(inbox: Inbox) {
  thread::spawn(move || {
    let mut input = io::stdin().lock();
    let mut line = Vec::new();
    // A line that cannot be read is an end as well: whoever wrote it has gone.
    while input.read_until(b'\n', &mut line).is_ok_and(|length| length > 0) {
      if let Some(order) = Order::read(&line) {
        inbox.put(Word::Order(order));
      }
      line.clear();
    }
    ends(&inbox);
  });
}

fn ends(inbox: &Inbox) -> ! {
  inbox.put(Word::Closed);
  thread::sleep(FAREWELL);
  process::exit(0)
}

pub fn speaker() -> (impl Fn(Said), Receiver<Said>) {
  let (says, said) = mpsc::channel();
  let says = move |word| {
    let _ = says.send(word);
  };
  (says, said)
}

/// On a thread of its own, for a runner that does not listen must not hold up the windows.
pub fn speak(said: Receiver<Said>, inbox: Inbox) {
  thread::spawn(move || {
    let mut output = io::stdout().lock();
    for word in said {
      let written = output.write_all(word.line().as_bytes()).and_then(|()| output.flush());
      if written.is_err() {
        ends(&inbox);
      }
    }
  });
}
