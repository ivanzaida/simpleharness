//! Keeps the connection of this computer to the relay, and answers a phone what the practice runner says.
//!
//! `remote connect <folder> <relay/code>` lets this computer in. `remote run <folder> <runner> <data of the runner>` serves.
//! While it runs, a line `offer` makes a code for a phone, and `say <words>` begins a practice chat.

mod chats;
mod kept;
mod line;
mod phone;

use std::path::PathBuf;
use std::time::Duration;

use secret::keys::{Keys, Public};
use secret::wire::comes_in::{ComesIn, Then};
use secret::wire::{JOIN, NO};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep};

use chats::Runner;
use kept::Kept;
use line::Line;
use phone::Serves;

pub type Any<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[tokio::main]
async fn main() -> Any<()> {
  let given: Vec<String> = std::env::args().skip(1).collect();
  let given: Vec<&str> = given.iter().map(String::as_str).collect();
  match given.as_slice() {
    ["connect", folder, line] => connect(PathBuf::from(folder), line).await,
    ["run", folder, runner, data] => run(PathBuf::from(folder), PathBuf::from(runner), PathBuf::from(data)).await,
    _ => Err("connect <folder> <relay/code>, or run <folder> <runner> <data>".into()),
  }
}

async fn connect(folder: PathBuf, line: &str) -> Any<()> {
  let (relay, code) = line.rsplit_once('/').ok_or("this is not a line such as relay.example/418206")?;
  let keys = Keys::new()?;
  let mut id = [0; 16];
  getrandom::fill(&mut id).map_err(|_| "no random numbers")?;
  let (mut comes, first) = ComesIn::new(code, id)?;
  let mut line = Line::new(relay).await?;
  line.say(JOIN, &[&first]).await?;
  loop {
    let heard = line.hear().await?;
    match heard.split_first() {
      Some((&JOIN, rest)) => match comes.hears(&keys, rest)? {
        Then::Say(says) => line.say(JOIN, &[&says]).await?,
        Then::In { there, .. } => {
          Kept::new(relay, &keys, &there)?.save(&folder)?;
          println!("this computer is connected to {relay}");
          return Ok(());
        }
      },
      Some((&NO, why)) => return Err(String::from_utf8_lossy(why).into()),
      _ => return Err("the relay says something unknown".into()),
    }
  }
}

async fn run(folder: PathBuf, runner: PathBuf, data: PathBuf) -> Any<()> {
  let mut kept = Kept::load(&folder)?;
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
        let ended = Serves::new(&mut kept, &folder, keys, line).serve(&mut runner, &mut commands).await;
        println!("the connection ended: {}", ended.err().map_or_else(|| "closed".into(), |error| error.to_string()));
      }
      Err(error) => println!("the relay is not reached: {error}"),
    }
    // At once, then a little later each time, and every minute in the end.
    sleep(Duration::from_secs([0, 1, 2, 5, 10, 30, 60][tries.min(6)])).await;
    tries += 1;
  }
}
