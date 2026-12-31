//! What the other devices may do here, and what a window here does there. What a phone asks and is told is JSON, and what a side
//! does not know it passes over.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use secret::keys::Keys;
use secret::session::{Opening, Session};
use secret::wire::lets_in::{LetsIn, Then};
use secret::wire::{GUEST_SAYS, Id, LET_IN, NO, OFFER, PASS, THERE, split};
use secret::{code, notice};
use serde::Deserialize;
use serde_json::{Value, json};
use simpleharness_link::local::Pipe;
use simpleharness_link::messages::Messages;
use simpleharness_link::runner::Way;
use simpleharness_link::serve::refuse_one;
use simpleharness_link::told::Told;
use tokio::sync::mpsc;
use tokio::time::sleep_until;

use crate::Any;
use crate::chats::{Happened, Runner, Shown};
use crate::kept::{Device, Kept};
use crate::line::Line;
use crate::streams::{STREAM, Streams};

/// Before what the one says who has begun a session, and before the answers of the other. Each of two computers can begin one.
const SHAKES: u8 = 0;
const SEALED: u8 = 1;
const ANSWERS: u8 = 2;
const SEALED_ANSWER: u8 = 3;

const FIRST: usize = 50;
const PACE: Duration = Duration::from_millis(150);
const CODE_HOLDS: Duration = Duration::from_secs(600);

pub struct Serves<'a> {
  kept: &'a mut Kept,
  folder: &'a Path,
  keys: Keys,
  line: Line,
  /// The sessions that others have begun with us.
  talks: HashMap<Id, Talks>,
  /// Those that we have begun, for a window here.
  ours: HashMap<Id, Ours>,
  here: HashSet<Id>,
  streams: Streams,
  offer: Option<Offer>,
}

struct Talks {
  session: Session,
  is_computer: bool,
  watches: Option<Watches>,
}

enum Ours {
  Shakes { opening: Box<Opening>, windows: Vec<Way> },
  Talks(Box<Session>),
}

struct Watches {
  chat: u64,
  version: u64,
  from: usize,
  had: Vec<Shown>,
}

struct Offer {
  code: String,
  is_computer: bool,
  until: Instant,
  guests: HashMap<[u8; 8], Guest>,
}

enum Guest {
  Comes(LetsIn),
  /// It is in once the relay has it in its list.
  Saved { last: Vec<u8>, session: Box<Session>, device: Device },
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Asks {
  chats: bool,
  open: Option<u64>,
  /// What the phone has of that chat: how many, and in which version.
  has: Option<(u64, usize)>,
  older: Option<usize>,
  close: bool,
  ping: Option<Value>,
}

/// Waits for ever if no window here is to be let in.
pub async fn comes(windows: &mut Option<Pipe>) -> Way {
  let Some(pipe) = windows else {
    return std::future::pending().await;
  };
  let (incoming, outgoing) = tokio::io::split(pipe.next().await);
  Way {
    incoming: Box::new(incoming),
    outgoing: Box::new(outgoing),
  }
}

/// The window shows why, and comes again once the person presses "Try again".
pub fn refuses(window: Way, why: &str) {
  let why = Told::said(why.to_owned());
  tokio::spawn(async move { refuse_one::<Messages>(window, &why).await });
}

impl<'a> Serves<'a> {
  pub fn new(kept: &'a mut Kept, folder: &'a Path, keys: Keys, line: Line) -> Self {
    Self {
      kept,
      folder,
      keys,
      line,
      talks: HashMap::new(),
      ours: HashMap::new(),
      here: HashSet::new(),
      streams: Streams::new(),
      offer: None,
    }
  }

  pub async fn serve(
    mut self,
    runner: &mut Runner,
    windows: &mut Option<Pipe>,
    commands: &mut mpsc::Receiver<String>,
  ) -> Any<()> {
    let mut due: Option<tokio::time::Instant> = None;
    let mut chats_changed = false;
    loop {
      tokio::select! {
        heard = self.line.hear() => self.hears(runner, &heard?).await?,
        Some(command) = commands.recv() => self.does(runner, &command).await?,
        window = comes(windows) => self.lets_a_window_in(window).await?,
        event = self.streams.next() => if let Some((place, frame)) = self.streams.tells(event) {
          self.seals(place.device, place.is_ours, &frame).await?;
        },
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
      ("offer", whom @ ("pc" | "phone")) => {
        let code = if whom == "pc" { code::to_paste()? } else { code::to_type()? };
        println!("for a {whom}, within 10 minutes: {}/{code}", self.kept.relay);
        self.offer = Some(Offer {
          code,
          is_computer: whom == "pc",
          until: Instant::now() + CODE_HOLDS,
          guests: HashMap::new(),
        });
        self.line.say(OFFER, &[&[1]]).await?;
      }
      ("say", words) => {
        runner.starts().await?;
        // The settings come with the first news.
        let chat = loop {
          match runner.says(words).await {
            Ok(chat) => break chat,
            Err(_) if !runner.is_known() => runner.next().await.map(drop)?,
            Err(error) => return Err(error),
          }
        };
        println!("chat {chat}");
      }
      ("devices", _) => {
        for device in &self.kept.devices {
          let is_here = self.here.contains(&device.public()?.id());
          println!("{}: {}", names(device), if is_here { "here" } else { "away" });
        }
        println!("{} windows work over this", self.streams.len());
      }
      _ => println!("offer pc, offer phone, say <words> or devices"),
    }
    Ok(())
  }

  async fn lets_a_window_in(&mut self, window: Way) -> Any<()> {
    let computers = || self.kept.devices.iter().filter(|device| device.is_computer);
    let is_here = |device: &&Device| device.public().is_ok_and(|public| self.here.contains(&public.id()));
    let computer = computers().find(is_here).or_else(|| computers().next());
    let Some(there) = computer.map(Device::public).transpose()? else {
      refuses(window, "No other computer is connected.");
      return Ok(());
    };
    let id = there.id();
    if !self.here.contains(&id) {
      refuses(window, "The other computer is offline.");
      return Ok(());
    }
    match self.ours.get_mut(&id) {
      Some(Ours::Talks(_)) => {
        let frame = self.streams.begins(id, window);
        self.seals(id, true, &frame).await
      }
      Some(Ours::Shakes { windows, .. }) => {
        windows.push(window);
        Ok(())
      }
      None => {
        let mut opening = Box::new(Opening::again(&self.keys, &there, true)?);
        let first = opening.says()?;
        let windows = vec![window];
        self.ours.insert(id, Ours::Shakes { opening, windows });
        self.line.say(PASS, &[&id, &[SHAKES], &first]).await
      }
    }
  }

  async fn hears(&mut self, runner: &mut Runner, heard: &[u8]) -> Any<()> {
    match heard.split_first() {
      Some((&PASS, rest)) => {
        let Some((id, rest)) = split::<16>(rest) else { return Ok(()) };
        let is_ours = matches!(rest.first(), Some(&(ANSWERS | SEALED_ANSWER)));
        let done = match is_ours {
          true => self.other_answers(id, rest).await,
          false => self.other_says(runner, id, rest).await,
        };
        if let Err(error) = done {
          println!("a device was cut off: {error}");
          self.forgets(id, is_ours);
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
        let Some((id, [is_there])) = split::<16>(rest) else { return Ok(()) };
        self.comes_or_goes(id, *is_there == 1);
      }
      Some((&NO, why)) => return Err(String::from_utf8_lossy(why).into()),
      _ => {}
    }
    Ok(())
  }

  fn comes_or_goes(&mut self, id: Id, is_there: bool) {
    let known = self.kept.devices.iter().find(|device| is(device, &id));
    println!("{} {}", known.map_or_else(|| "a device".into(), names), if is_there { "is here" } else { "went" });
    let was_here = match is_there {
      true => !self.here.insert(id),
      false => self.here.remove(&id),
    };
    // One that comes anew has none of the old sessions. If it was not here before, its first words can have overtaken this.
    if was_here {
      self.forgets(id, true);
      self.forgets(id, false);
    }
  }

  fn forgets(&mut self, id: Id, is_ours: bool) {
    self.streams.forget(id, is_ours);
    match is_ours {
      true => drop(self.ours.remove(&id)),
      false => drop(self.talks.remove(&id)),
    }
  }

  async fn guest_says(&mut self, guest: [u8; 8], says: &[u8]) -> Any<()> {
    let offer = self.offer.as_mut().filter(|offer| offer.until > Instant::now()).ok_or("no code holds")?;
    let Guest::Comes(comes) = offer.guests.entry(guest).or_insert(Guest::Comes(LetsIn::Waits)) else {
      return Err("it is in already".into());
    };
    match comes.hears(&offer.code, &self.keys, says)? {
      Then::Say(says) => self.line.say(GUEST_SAYS, &[&guest, &says]).await,
      Then::In { last, session, new } => {
        let is_computer = offer.is_computer;
        let device = Device {
          key: STANDARD.encode(new.to_bytes()),
          name: if is_computer { "the other PC" } else { "the phone" }.into(),
          is_computer,
          notice_key: STANDARD.encode(&notice::key()[..]),
        };
        offer.guests.insert(guest, Guest::Saved { last, session, device });
        self.line.say(LET_IN, &[&guest, &new.to_bytes()]).await
      }
    }
  }

  async fn guest_is_in(&mut self, guest: [u8; 8]) -> Any<()> {
    let saved = self.offer.take().and_then(|mut offer| offer.guests.remove(&guest));
    let Some(Guest::Saved { last, mut session, device }) = saved else {
      return Ok(());
    };
    // Before it can come: it does so at once.
    println!("added: {}", names(&device));
    let notice_key = device.notice_key.clone();
    self.kept.devices.push(device);
    self.kept.save(self.folder)?;
    self.line.say(GUEST_SAYS, &[&guest, &last]).await?;
    let welcome = json!({
      "relay": STANDARD.encode(self.kept.relay_key()?),
      "name": std::env::var("COMPUTERNAME").unwrap_or_else(|_| "a computer".into()),
      "notice_key": notice_key,
    });
    for piece in session.seal(welcome.to_string().as_bytes())? {
      self.line.say(GUEST_SAYS, &[&guest, &piece]).await?;
    }
    Ok(())
  }

  async fn other_answers(&mut self, id: Id, says: &[u8]) -> Any<()> {
    match (says.split_first(), self.ours.remove(&id)) {
      (Some((&ANSWERS, answer)), Some(Ours::Shakes { mut opening, windows })) => {
        opening.hears(answer)?;
        self.ours.insert(id, Ours::Talks(Box::new(opening.done()?)));
        for window in windows {
          let frame = self.streams.begins(id, window);
          self.seals(id, true, &frame).await?;
        }
        Ok(())
      }
      (Some((&SEALED_ANSWER, sealed)), Some(Ours::Talks(mut session))) => {
        let text = session.open(sealed)?;
        self.ours.insert(id, Ours::Talks(session));
        let Some(text) = text else { return Ok(()) };
        let frame = text.strip_prefix(&[STREAM]).ok_or("it says something unknown")?;
        // Whoever we have asked gets no runner of ours by this.
        self.streams.hears(id, true, frame, || None::<std::future::Ready<Any<Way>>>)
      }
      _ => Err("it answers what nobody has asked".into()),
    }
  }

  async fn other_says(&mut self, runner: &mut Runner, id: Id, says: &[u8]) -> Any<()> {
    match says.split_first() {
      Some((&SHAKES, first)) => {
        let device = self.kept.devices.iter().find(|device| is(device, &id)).ok_or("it is not in our list")?;
        let is_computer = device.is_computer;
        let mut opening = Opening::again(&self.keys, &device.public()?, false)?;
        opening.hears(first)?;
        let answer = opening.says()?;
        self.streams.forget(id, false);
        self.line.say(PASS, &[&id, &[ANSWERS], &answer]).await?;
        let talks = Talks {
          session: opening.done()?,
          is_computer,
          watches: None,
        };
        self.talks.insert(id, talks);
        Ok(())
      }
      Some((&SEALED, sealed)) => {
        let talks = self.talks.get_mut(&id).ok_or("it has no session")?;
        let is_computer = talks.is_computer;
        let Some(text) = talks.session.open(sealed)? else { return Ok(()) };
        let Some(frame) = text.strip_prefix(&[STREAM]) else {
          return self.phone_asks(runner, id, serde_json::from_slice(&text)?).await;
        };
        let runner = runner.local();
        let opens = || is_computer.then(|| async move { runner.reaches().await });
        self.streams.hears(id, false, frame, opens)
      }
      _ => Err("it says something unknown".into()),
    }
  }

  async fn seals(&mut self, id: Id, is_ours: bool, text: &[u8]) -> Any<()> {
    let (kind, session) = match is_ours {
      true => match self.ours.get_mut(&id) {
        Some(Ours::Talks(session)) => (SEALED, &mut **session),
        _ => return Ok(()),
      },
      false => match self.talks.get_mut(&id) {
        Some(talks) => (SEALED_ANSWER, &mut talks.session),
        None => return Ok(()),
      },
    };
    for piece in session.seal(text)? {
      self.line.say(PASS, &[&id, &[kind], &piece]).await?;
    }
    Ok(())
  }

  /// All of these only look. There is no ask that changes something, so none can be let through.
  async fn phone_asks(&mut self, runner: &mut Runner, id: Id, asks: Asks) -> Any<()> {
    if let Some(ping) = asks.ping {
      self.says(id, &json!({ "pong": ping })).await?;
    }
    if asks.chats {
      runner.starts().await?;
      // They come once, soon after the runner is reached.
      while !runner.is_known() {
        runner.next().await?;
      }
      let chats = json!({ "chats": runner.overview() });
      self.says(id, &chats).await?;
    }
    if asks.close
      && let Some(talks) = self.talks.get_mut(&id)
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
        if let Some(talks) = self.talks.get_mut(&id) {
          talks.watches = Some(Watches { chat, version, from, had: shown });
        }
      }
    }
    if let Some(before) = asks.older
      && let Some(watches) = self.talks.get_mut(&id).and_then(|talks| talks.watches.as_mut())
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
    let phones = self.talks.iter().filter(|(_, talks)| !talks.is_computer);
    let ids: Vec<Id> = phones.map(|(id, _)| *id).collect();
    for id in ids {
      if chats_changed {
        self.says(id, &json!({ "chats": runner.overview() })).await?;
      }
      let Some((chat, version, shown)) = &watched else { continue };
      let Some(watches) = self.talks.get_mut(&id).and_then(|talks| talks.watches.as_mut()) else { continue };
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
    let text = says.to_string();
    self.seals(id, false, text.as_bytes()).await?;
    Ok(text.len())
  }
}

fn lines(chat: u64, version: u64, from: usize, shown: &[Shown]) -> Value {
  json!({ "lines": { "chat": chat, "version": version, "from": from, "all": shown.len(), "lines": &shown[from..] } })
}

fn is(device: &Device, id: &Id) -> bool {
  device.public().is_ok_and(|public| public.id() == *id)
}

fn names(device: &Device) -> String {
  format!("{} ({})", device.name, if device.is_computer { "a computer" } else { "a phone" })
}
