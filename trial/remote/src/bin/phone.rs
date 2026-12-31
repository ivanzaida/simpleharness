//! Does what the app on a phone does, in a terminal: to try the other side, and to show the app how it goes.
//!
//! `phone connect <folder> <relay/code>`, then `phone chats <folder>` or `phone open <folder> <chat>`, which goes on.

#[path = "../kept.rs"]
#[allow(dead_code)]
mod kept;
#[path = "../line.rs"]
mod line;

use std::path::Path;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use secret::keys::{Keys, Public};
use secret::session::{Opening, Session};
use secret::wire::comes_in::{ComesIn, Then};
use secret::wire::{Id, JOIN, NO, PASS, THERE};
use serde_json::{Value, json};
use tokio::time::timeout;

use kept::{Device, Kept};
use line::Line;

pub type Any<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[tokio::main]
async fn main() -> Any<()> {
  let given: Vec<String> = std::env::args().skip(1).collect();
  let given: Vec<&str> = given.iter().map(String::as_str).collect();
  match given.as_slice() {
    ["connect", folder, line] => connect(Path::new(folder), line).await,
    ["chats", folder] => {
      let mut talks = Talks::new(Path::new(folder)).await?;
      talks.asks(&json!({ "chats": true })).await?;
      let (said, length) = talks.hears().await?;
      println!("{length} bytes after {} ms", talks.began.elapsed().as_millis());
      println!("{said:#}");
      Ok(())
    }
    ["open", folder, chat] => {
      let mut talks = Talks::new(Path::new(folder)).await?;
      talks.asks(&json!({ "open": chat.parse::<u64>()? })).await?;
      while let Ok(said) = timeout(Duration::from_secs(20), talks.hears()).await {
        let (said, length) = said?;
        let lines = &said["lines"];
        let Some(new) = lines["lines"].as_array() else { continue };
        println!("-- {} ms, {length} bytes: from {} of {}", talks.began.elapsed().as_millis(), lines["from"], lines["all"]);
        for line in new {
          let text = line["text"].as_str().unwrap_or_default();
          println!("{:>8}  {}", line["kind"].as_str().unwrap_or_default(), text.lines().next().unwrap_or_default());
        }
      }
      Ok(())
    }
    _ => Err("connect <folder> <relay/code>, chats <folder> or open <folder> <chat>".into()),
  }
}

async fn connect(folder: &Path, line: &str) -> Any<()> {
  let (relay, code) = line.rsplit_once('/').ok_or("this is not a line such as relay.example/418206")?;
  let keys = Keys::new()?;
  let mut id = [0; 16];
  getrandom::fill(&mut id).map_err(|_| "no random numbers")?;
  let (mut comes, first) = ComesIn::new(code, id)?;
  let mut line = Line::new(relay).await?;
  line.say(JOIN, &[&first]).await?;
  let mut talks: Option<(Session, Public)> = None;
  loop {
    let heard = line.hear().await?;
    let rest = match heard.split_first() {
      Some((&JOIN, rest)) => rest,
      Some((&NO, why)) => return Err(String::from_utf8_lossy(why).into()),
      _ => return Err("the relay says something unknown".into()),
    };
    if let Some((session, there)) = &mut talks {
      let Some(said) = session.open(rest)? else { continue };
      let said: Value = serde_json::from_slice(&said)?;
      let relay_key = STANDARD.decode(said["relay"].as_str().ok_or("the computer does not name the relay")?)?;
      let mut kept = Kept::new(relay, &keys, &Public::from_bytes(&relay_key)?)?;
      kept.devices.push(Device {
        key: STANDARD.encode(there.to_bytes()),
        name: said["name"].as_str().unwrap_or_default().into(),
        is_computer: true,
        notice_key: said["notice_key"].as_str().unwrap_or_default().into(),
      });
      kept.save(folder)?;
      println!("connected with {}", said["name"]);
      return Ok(());
    }
    match comes.hears(&keys, rest)? {
      Then::Say(says) => line.say(JOIN, &[&says]).await?,
      Then::In { session, there } => talks = Some((*session, there)),
    }
  }
}

struct Talks {
  line: Line,
  computer: Id,
  session: Session,
  began: Instant,
}

impl Talks {
  async fn new(folder: &Path) -> Any<Self> {
    let began = Instant::now();
    let kept = Kept::load(folder)?;
    let keys = kept.keys()?;
    let there = kept.devices.first().ok_or("no computer is known")?.public()?;
    let computer = there.id();
    let mut line = Line::known(&kept.relay, &keys, &Public::from_bytes(&kept.relay_key()?)?).await?;
    println!("the relay knows us after {} ms", began.elapsed().as_millis());
    let mut opening = Opening::again(&keys, &there, true)?;
    line.say(PASS, &[&computer, &[0], &opening.says()?]).await?;
    let session = loop {
      let heard = timeout(Duration::from_secs(15), line.hear()).await??;
      match heard.split_first() {
        Some((&PASS, rest)) if rest.starts_with(&computer) && rest.get(16) == Some(&2) => {
          opening.hears(&rest[17..])?;
          break opening.done()?;
        }
        Some((&THERE, rest)) if rest.starts_with(&computer) && rest.get(16) == Some(&0) => {
          return Err("the computer is away".into());
        }
        Some((&NO, why)) => return Err(String::from_utf8_lossy(why).into()),
        _ => {}
      }
    };
    println!("the computer knows us after {} ms", began.elapsed().as_millis());
    Ok(Self { line, computer, session, began })
  }

  async fn asks(&mut self, what: &Value) -> Any<()> {
    for piece in self.session.seal(what.to_string().as_bytes())? {
      self.line.say(PASS, &[&self.computer, &[1], &piece]).await?;
    }
    Ok(())
  }

  async fn hears(&mut self) -> Any<(Value, usize)> {
    loop {
      let heard = self.line.hear().await?;
      match heard.split_first() {
        Some((&PASS, rest)) if rest.starts_with(&self.computer) && rest.get(16) == Some(&3) => {
          if let Some(said) = self.session.open(&rest[17..])? {
            return Ok((serde_json::from_slice(&said)?, said.len()));
          }
        }
        Some((&THERE, rest)) if rest.starts_with(&self.computer) && rest.get(16) == Some(&0) => {
          return Err("the computer went".into());
        }
        _ => {}
      }
    }
  }
}
