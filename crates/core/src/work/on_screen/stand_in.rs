use std::fs::OpenOptions;
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::process::exit;
use std::thread;

use simpleharness_link::on_screen::{ALIVE_EVERY, Said};

/// In place of the program that draws, where nobody is to see anything on their screen: for tests, and for agents that only
/// practise. What it is told can go into a file, a line for each order.
pub fn stand_in(into: Option<&Path>) -> ! {
  let mut kept = into.and_then(|file| OpenOptions::new().create(true).append(true).open(file).ok());
  thread::spawn(|| {
    say(Said::Ready);
    loop {
      thread::sleep(ALIVE_EVERY);
      say(Said::Alive);
    }
  });
  for line in io::stdin().lock().lines() {
    let Ok(line) = line else { break };
    if let Some(kept) = &mut kept {
      let _ = writeln!(kept, "{line}");
    }
  }
  exit(0)
}

fn say(said: Said) {
  let mut output = io::stdout().lock();
  if output
    .write_all(said.line().as_bytes())
    .and_then(|()| output.flush())
    .is_err()
  {
    exit(0)
  }
}
