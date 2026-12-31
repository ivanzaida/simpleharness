//! What a phone may ask and what it is told. Each message is JSON, and what a side does not know it passes over.

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use secret::keys::Keys;
use secret::notice;
use secret::session::{Opening, Session};
use secret::wire::lets_in::{LetsIn, Then};
use secret::wire::{GUEST_SAYS, Id, LET_IN, NO, OFFER, PASS, THERE, split};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio::time::sleep_until;

use crate::Any;
use crate::chats::{Happened, Runner, Shown};
use crate::kept::{Kept, Phone};
use crate::line::Line;

/// Before what two devices say to each other.
const SHAKES: u8 = 0;
const SEALED: u8 = 1;

const FIRST: usize = 50;
const PACE: Duration = Duration::from_millis(150);
const CODE_HOLDS: Duration = Duration::from_secs(600);

pub struct Serves<'a> {
  kept: &'a mut Kept,
  folder: &'a Path,
  keys: Keys,
  line: Line,
  phones: HashMap<Id, Talks>,
  offer: Option<Offer>,
}

struct Talks {
  session: Session,
  watches: Option<Watches>,
}

struct Watches {
  chat: u64,
  version: u64,
  from: usize,
  had: Vec<Shown>,
}

struct Offer {
  code: String,
  until: Instant,
  guests: HashMap<[u8; 8], Guest>,
}

enum Guest {
  Comes(LetsIn),
  /// It is in once the relay has it in its list.
  Saved { last: Vec<u8>, session: Box<Session>, phone: Phone },
}

#[derive(Deserialize)]
#[serde(default)]
#[derive(Default)]
struct Asks {
  chats: bool,
  open: Option<u64>,
  /// What the phone has of that chat: how many, and in which version.
  has: Option<(u64, usize)>,
  older: Option<usize>,
  close: bool,
  ping: Option<Value>,
}

impl<'a> Serves<'a> {
  pub fn new(kept: &'a mut Kept, folder: &'a Path, keys: Keys, line: Line) -> Self {
    Self {
      kept,
      folder,
      keys,
      line,
      phones: HashMap::new(),
      offer: None,
    }
  }

  pub async fn serve(mut self, runner: &mut Runner, commands: &mut mpsc::Receiver<String>) -> Any<()> {
    let mut due: Option<tokio::time::Instant> = None;
    let mut chats_changed = false;
    loop {
      tokio::select! {
        heard = self.line.hear() => self.hears(runner, &heard?).await?,
        Some(command) = commands.recv() => self.does(runner, &command).await?,
        happened = runner.next() => match happened {
          Ok(Happened::Nothing) => {}
          Ok(happened) => {
            chats_changed |= !matches!(happened, Happened::Chat);
            due.get_or_insert_with(|| tokio::time::Instant::now() + PACE);
          }
          Err(error) => println!("the runner is gone: {error}"),
        },
        () = async { sleep_until(due.unwrap_or_else(tokio::time::Instant::now)).await }, if due.is_some() => {
          due = None;
          self.tells(runner, std::mem::take(&mut chats_changed)).await?;
        }
      }
    }
  }

  async fn does(&mut self, runner: &mut Runner, command: &str) -> Any<()> {
    match command.trim().split_once(' ').unwrap_or((command.trim(), "")) {
      ("offer", _) => {
        let mut bytes = [0; 4];
        getrandom::fill(&mut bytes).map_err(|_| "no random numbers")?;
        let code = format!("{:06}", u32::from_le_bytes(bytes) % 1_000_000);
        println!("for a phone, within 10 minutes: {}/{code}", self.kept.relay);
        self.offer = Some(Offer {
          code,
          until: Instant::now() + CODE_HOLDS,
          guests: HashMap::new(),
        });
        self.line.say(OFFER, &[&[1]]).await?;
      }
      ("say", words) => {
        runner.starts().await?;
        // The settings come with the first news.
        while runner.overview().is_empty() && runner.says(words).await.is_err() {
          runner.next().await?;
        }
        if !runner.overview().is_empty() {
          println!("chat {}", runner.says(words).await?);
        }
      }
      ("phones", _) => println!("{} in the list, {} here", self.kept.phones.len(), self.phones.len()),
      _ => println!("offer, say <words> or phones"),
    }
    Ok(())
  }

  async fn hears(&mut self, runner: &mut Runner, heard: &[u8]) -> Any<()> {
    match heard.split_first() {
      Some((&PASS, rest)) => {
        let Some((id, rest)) = split::<16>(rest) else { return Ok(()) };
        if let Err(error) = self.phone_says(runner, id, rest).await {
          println!("a phone was cut off: {error}");
          self.phones.remove(&id);
        }
      }
      Some((&GUEST_SAYS, rest)) => {
        let Some((guest, rest)) = split::<8>(rest) else { return Ok(()) };
        if let Err(error) = self.guest_says(guest, rest).await {
          println!("a new device was refused: {error}");
          if let Some(offer) = &mut self.offer {
            offer.guests.remove(&guest);
          }
        }
      }
      Some((&LET_IN, rest)) => {
        let Some((guest, _)) = split::<8>(rest) else { return Ok(()) };
        self.guest_is_in(guest).await?;
      }
      Some((&THERE, rest)) => {
        if let Some((id, [0])) = split::<16>(rest) {
          self.phones.remove(&id);
          println!("a phone went");
        }
      }
      Some((&NO, why)) => return Err(String::from_utf8_lossy(why).into()),
      _ => {}
    }
    Ok(())
  }

  async fn guest_says(&mut self, guest: [u8; 8], says: &[u8]) -> Any<()> {
    let offer = self.offer.as_mut().filter(|offer| offer.until > Instant::now()).ok_or("no code holds")?;
    let Guest::Comes(comes) = offer.guests.entry(guest).or_insert(Guest::Comes(LetsIn::Waits)) else {
      return Err("it is in already".into());
    };
    match comes.hears(&offer.code, &self.keys, says)? {
      Then::Say(says) => self.line.say(GUEST_SAYS, &[&guest, &says]).await,
      Then::In { last, session, new } => {
        let phone = Phone {
          key: STANDARD.encode(new.to_bytes()),
          notice_key: STANDARD.encode(&notice::key()[..]),
        };
        offer.guests.insert(guest, Guest::Saved { last, session, phone });
        self.line.say(LET_IN, &[&guest, &new.to_bytes()]).await
      }
    }
  }

  async fn guest_is_in(&mut self, guest: [u8; 8]) -> Any<()> {
    let Some(Guest::Saved { last, mut session, phone }) = self.offer.take().and_then(|mut offer| offer.guests.remove(&guest))
    else {
      return Ok(());
    };
    self.line.say(GUEST_SAYS, &[&guest, &last]).await?;
    let welcome = json!({
      "relay": STANDARD.encode(self.kept.relay_key()?),
      "name": "Practice PC",
      "notice_key": phone.notice_key,
    });
    for piece in session.seal(welcome.to_string().as_bytes())? {
      self.line.say(GUEST_SAYS, &[&guest, &piece]).await?;
    }
    self.kept.phones.push(phone);
    self.kept.save(self.folder)?;
    println!("a phone was added");
    Ok(())
  }

  async fn phone_says(&mut self, runner: &mut Runner, id: Id, says: &[u8]) -> Any<()> {
    match says.split_first() {
      Some((&SHAKES, first)) => {
        let known = self.kept.phones.iter().filter_map(|phone| phone.public().ok());
        let phone = known.into_iter().find(|phone| phone.id() == id).ok_or("it is not in our list")?;
        let mut opening = Opening::again(&self.keys, &phone, false)?;
        opening.hears(first)?;
        let answer = opening.says()?;
        self.line.say(PASS, &[&id, &[SHAKES], &answer]).await?;
        let session = opening.done()?;
        self.phones.insert(id, Talks { session, watches: None });
        Ok(())
      }
      Some((&SEALED, sealed)) => {
        let talks = self.phones.get_mut(&id).ok_or("it has no session")?;
        match talks.session.open(sealed)? {
          Some(text) => self.phone_asks(runner, id, serde_json::from_slice(&text)?).await,
          None => Ok(()),
        }
      }
      _ => Err("it says something unknown".into()),
    }
  }

  /// All of these only look. There is no ask that changes something, so none can be let through.
  async fn phone_asks(&mut self, runner: &mut Runner, id: Id, asks: Asks) -> Any<()> {
    if let Some(ping) = asks.ping {
      self.says(id, &json!({ "pong": ping })).await?;
    }
    if asks.chats {
      runner.starts().await?;
      let chats = json!({ "chats": runner.overview() });
      self.says(id, &chats).await?;
    }
    if asks.close
      && let Some(talks) = self.phones.get_mut(&id)
    {
      talks.watches = None;
    }
    if let Some(chat) = asks.open {
      let began = Instant::now();
      runner.starts().await?;
      runner.watches(chat).await?;
      if let Some((_, version, shown)) = runner.watched() {
        // The last one may have grown since the phone got it.
        let has = asks.has.filter(|(its, count)| *its == version && *count > 0 && *count <= shown.len());
        let from = has.map_or(shown.len().saturating_sub(FIRST), |(_, count)| count - 1);
        let says = lines(chat, version, from, &shown);
        let length = self.says(id, &says).await?;
        println!("opened a chat of {}, told {} in {length} bytes after {} ms", shown.len(), shown.len() - from, began.elapsed().as_millis());
        if let Some(talks) = self.phones.get_mut(&id) {
          talks.watches = Some(Watches { chat, version, from, had: shown });
        }
      }
    }
    if let Some(before) = asks.older
      && let Some(watches) = self.phones.get_mut(&id).and_then(|talks| talks.watches.as_mut())
    {
      let before = before.min(watches.had.len());
      let from = before.saturating_sub(FIRST);
      watches.from = watches.from.min(from);
      let says = json!({ "older": { "chat": watches.chat, "from": from, "lines": &watches.had[from..before] } });
      self.says(id, &says).await?;
    }
    Ok(())
  }

  async fn tells(&mut self, runner: &Runner, chats_changed: bool) -> Any<()> {
    let watched = runner.watched();
    let ids: Vec<Id> = self.phones.keys().copied().collect();
    for id in ids {
      if chats_changed {
        self.says(id, &json!({ "chats": runner.overview() })).await?;
      }
      let Some((chat, version, shown)) = &watched else { continue };
      let Some(watches) = self.phones.get_mut(&id).and_then(|talks| talks.watches.as_mut()) else { continue };
      if watches.chat != *chat {
        continue;
      }
      let same = shown.iter().zip(&watches.had).take_while(|(new, old)| new == old).count();
      if same == shown.len() && same == watches.had.len() {
        continue;
      }
      let from = same.max(watches.from.min(shown.len()));
      (watches.version, watches.had) = (*version, shown.clone());
      let says = lines(*chat, *version, from, shown);
      self.says(id, &says).await?;
    }
    Ok(())
  }

  async fn says(&mut self, id: Id, says: &Value) -> Any<usize> {
    let Some(talks) = self.phones.get_mut(&id) else { return Ok(0) };
    let text = says.to_string();
    for piece in talks.session.seal(text.as_bytes())? {
      self.line.say(PASS, &[&id, &[SEALED], &piece]).await?;
    }
    Ok(text.len())
  }
}

fn lines(chat: u64, version: u64, from: usize, shown: &[Shown]) -> Value {
  json!({ "lines": { "chat": chat, "version": version, "from": from, "all": shown.len(), "lines": &shown[from..] } })
}
