//! Keeps the connection of this computer to the relay. It gives the runner here to the other computers, lets a phone look at its
//! chats, and lets a window here work with the runner of another computer.
//!
//! `remote connect <folder> <relay/code>` lets this computer in.
//! `remote run <folder> <runner> <data of the runner> [<data folder that a window here opens>]` serves.
//! While it runs, `offer pc` and `offer phone` make a code for a new device, and `say <words>` begins a practice chat.

mod chats;
mod joins;
mod kept;
mod line;
mod serves;
mod streams;

use std::path::PathBuf;
use std::time::Duration;

use secret::keys::Public;
use simpleharness_link::local::Pipe;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep_until};

use chats::Runner;
use kept::Kept;
use line::Line;
use serves::{Serves, refuses};

pub type Any<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[tokio::main]
async fn main() -> Any<()> {
  let given: Vec<String> = std::env::args().skip(1).collect();
  let given: Vec<&str> = given.iter().map(String::as_str).collect();
  match given.as_slice() {
    ["connect", folder, line] => {
      println!("connected with {}", joins::joins(folder.as_ref(), line).await?);
      Ok(())
    }
    ["run", folder, runner, data] => run(folder.into(), runner.into(), data.into(), None).await,
    ["run", folder, runner, data, window] => run(folder.into(), runner.into(), data.into(), Some(window.into())).await,
    _ => Err("connect <folder> <relay/code>, or run <folder> <runner> <data> [<folder for a window here>]".into()),
  }
}

async fn run(folder: PathBuf, runner: PathBuf, data: PathBuf, window: Option<PathBuf>) -> Any<()> {
  let mut kept = Kept::load(&folder)?;
  let mut windows = match &window {
    Some(folder) => Some(Pipe::claim(folder).await?),
    None => None,
  };
  let (typed, mut commands) = mpsc::channel(8);
  tokio::spawn(async move {
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    while let Ok(Some(line)) = lines.next_line().await {
      let _ = typed.send(line).await;
    }
    // Started with the sign-in it has no input, and goes on without.
    std::future::pending::<()>().await;
  });
  let mut runner = Runner::new(runner, data);
  let mut tries = 0;
  loop {
    let began = Instant::now();
    let relay = Public::from_bytes(&kept.relay_key()?)?;
    let keys = kept.keys()?;
    match Line::known(&kept.relay, &keys, &relay).await {
      Ok(line) => {
        println!("connected to the relay in {} ms", began.elapsed().as_millis());
        tries = 0;
        let serves = Serves::new(&mut kept, &folder, keys, line);
        let ended = serves.serve(&mut runner, &mut windows, &mut commands).await;
        println!("the connection ended: {}", ended.err().map_or_else(|| "closed".into(), |error| error.to_string()));
      }
      Err(error) => println!("the relay is not reached: {error}"),
    }
    // At once, then a little later each time, and every minute in the end.
    let again = Instant::now() + Duration::from_secs([0, 1, 2, 5, 10, 30, 60][tries.min(6)]);
    tries += 1;
    loop {
      tokio::select! {
        () = sleep_until(again) => break,
        window = serves::comes(&mut windows) => refuses(window, "The relay does not answer."),
      }
    }
  }
}
