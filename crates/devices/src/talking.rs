//! While this computer is at the relay: who else is there, what they may do here, and what a window here does there.

use std::collections::{HashMap, HashSet};
use std::future::Ready;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use simpleharness_link::devices::{Ask, Line as LineIs, Offered, Reply, Updating};
use simpleharness_link::messages::Messages;
use simpleharness_link::phone::Phone;
use simpleharness_link::runner::Way;
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::wire::is_newer;
use simpleharness_sealed::code;
use simpleharness_sealed::keys::Keys;
use simpleharness_sealed::session::{Opening, Session};
use simpleharness_sealed::wire::lets_in::{LetsIn, Then};
use simpleharness_sealed::wire::{GUEST_SAYS, Id, LET_IN, LISTED, OF_A_PHONE, OFFER, PASS, REMOVE, THERE, split};
use tokio::sync::watch;

use crate::hello::Hello;
use crate::joins::Welcome;
use crate::keeper::Keeper;
use crate::kept::{Device, hex, id_of};
use crate::line::{Line, LineError};
use crate::streams::Streams;
use crate::{Asked, Gives, Wanted, refuse_here, refusing};

/// Before what the one says who has begun a session, and before the answers of the other. Each of two computers begins one: in
/// it, it is given the runner of the other.
const SHAKES: u8 = 0;
const SEALED: u8 = 1;
const ANSWERS: u8 = 2;
const SEALED_ANSWER: u8 = 3;
/// The session that the other has begun is not there, or this computer does not know the other one yet.
const LOST: u8 = 4;

/// The first byte of what is sealed.
const HELLO: u8 = 1;
const STREAM: u8 = 2;
const UPDATE: u8 = 3;

/// Each allows one guess of six digits. Nobody else counts them, and the relay itself could be the one that guesses.
const TRIES: u32 = 5;
const CODE_HOLDS: Duration = Duration::from_secs(600);
/// The relay says who they are, and can say what it likes.
const MOST_HERE: usize = 100;
const MOST_GUESTS: usize = 100;
/// The relay can tell of a new one a moment before the device does that has let it in.
const UNKNOWN_FOR: Duration = Duration::from_secs(5);

pub enum Ended {
  Lost,
  /// The person has disconnected this computer here.
  Disconnected,
  /// Somebody has done that at another one.
  Removed,
  /// So says the relay alone.
  NotIn,
}

pub struct Talking<'a> {
  keeper: &'a mut Keeper,
  keys: Keys,
  own: Id,
  line: Line,
  theirs: HashMap<Id, Session>,
  ours: HashMap<Id, Ours>,
  here: HashSet<Id>,
  /// They have not heard of this computer yet, and come by themselves once they have.
  strangers: HashSet<Id>,
  listed: Vec<Id>,
  /// Only the relay has told of these.
  unknown: HashMap<Id, Instant>,
  streams: Streams,
  offer: Option<Offer>,
  /// This computer, for others.
  updating: Option<watch::Receiver<Updating>>,
  /// The others, as each has said it last.
  updating_there: HashMap<Id, Updating>,
}

enum Ours {
  Shakes { opening: Box<Opening>, windows: Vec<Way> },
  Talks(Box<Session>),
}

struct Offer {
  code: String,
  for_phone: String,
  tries_of_phones: u32,
  until: Instant,
  guests: HashMap<[u8; 8], (Instant, Guest)>,
}

enum Guest {
  Comes {
    is_phone: bool,
    lets_in: LetsIn,
  },
  /// It is in once the relay has it in its list.
  Saved {
    last: Vec<u8>,
    session: Box<Session>,
    device: Device,
  },
}

impl Offer {
  fn begins(&mut self, is_phone: bool) -> Result<(Instant, Guest), LineError> {
    if is_phone {
      self.tries_of_phones += 1;
      if self.tries_of_phones > TRIES {
        return Err(LineError::Unknown);
      }
    }
    self.has_room();
    let lets_in = LetsIn::Waits;
    Ok((Instant::now(), Guest::Comes { is_phone, lets_in }))
  }

  /// Those that only begin and never go on are strangers. An honest one is through in a moment.
  fn has_room(&mut self) {
    if self.guests.len() >= MOST_GUESTS {
      let oldest = self.guests.iter().min_by_key(|(_, (came, _))| *came);
      if let Some(oldest) = oldest.map(|(guest, _)| *guest) {
        self.guests.remove(&oldest);
      }
    }
  }
}

impl<'a> Talking<'a> {
  pub fn new(keeper: &'a mut Keeper, keys: Keys, line: Line) -> Self {
    let updating = match &keeper.gives {
      Gives::Computer { updates, .. } => Some(updates.stands()),
      Gives::Nothing => None,
    };
    Self {
      updating,
      updating_there: HashMap::new(),
      keeper,
      own: keys.public().id(),
      keys,
      line,
      theirs: HashMap::new(),
      ours: HashMap::new(),
      here: HashSet::new(),
      strangers: HashSet::new(),
      listed: Vec::new(),
      unknown: HashMap::new(),
      streams: Streams::default(),
      offer: None,
    }
  }

  pub async fn talks(mut self) -> Ended {
    let ended = match self.goes_on().await {
      Ok(ended) => ended,
      Err(LineError::Removed) => Ended::Removed,
      Err(LineError::NotIn) => Ended::NotIn,
      Err(error) => {
        tracing::info!(%error, "the connection to the relay is lost");
        Ended::Lost
      }
    };
    self.line.close().await;
    ended
  }

  async fn goes_on(&mut self) -> Result<Ended, LineError> {
    let gone = self
      .keeper
      .kept
      .said()
      .map(|said| said.gone.clone())
      .unwrap_or_default();
    // Those that were removed while the relay was away.
    for id in gone.iter().filter_map(|id| id_of(id)) {
      self.line.say(REMOVE, &[&id]).await?;
    }
    loop {
      let next_unknown = self.looks_for_unknown();
      self.shows();
      // A code that somebody carries to another computer has to be good there, whether or not the window is still open here.
      self
        .keeper
        .shown
        .carries(!self.streams.is_empty() || self.offer.is_some());
      let offer_ends = self.offer.as_ref().map(|offer| offer.until);
      tokio::select! {
        heard = self.line.hear() => self.hears(&heard?).await?,
        () = changes(&mut self.updating) => self.greets_all().await?,
        () = ends(offer_ends) => self.offer = None,
        () = ends(next_unknown) => {}
        Some(asked) = self.keeper.asked.recv() => if self.asked(asked).await? {
          return Ok(Ended::Disconnected);
        },
        (id, window) = self.keeper.doors.next() => self.lets_a_window_in(id, window).await?,
        event = self.streams.next() => if let Some((place, frame)) = self.streams.tells(event) {
          self.seals(place.device, place.is_ours, STREAM, &frame).await?;
        },
      }
    }
  }

  /// When the next one has been unknown for long enough to be shown.
  fn looks_for_unknown(&mut self) -> Option<Instant> {
    let said = self.keeper.kept.said()?;
    let known: HashSet<Id> = said.devices.iter().filter_map(Device::id).collect();
    let all: HashSet<Id> = self.listed.iter().chain(&self.here).copied().collect();
    let is_unknown = |id: &Id| *id != self.own && !known.contains(id) && !said.gone.contains(&hex(id));
    let unknown: HashSet<Id> = all.into_iter().filter(is_unknown).collect();
    self.unknown.retain(|id, _| unknown.contains(id));
    for id in unknown {
      self.unknown.entry(id).or_insert_with(Instant::now);
    }
    let shown_at = self.unknown.values().map(|since| *since + UNKNOWN_FOR);
    shown_at.filter(|at| *at > Instant::now()).min()
  }

  fn shows(&self) {
    let unknown = self.unknown.iter().filter(|(_, since)| since.elapsed() >= UNKNOWN_FOR);
    let mut unknown: Vec<Id> = unknown.map(|(id, _)| *id).collect();
    unknown.sort_unstable();
    let line = LineIs::Connected;
    self.keeper.shows(line, &self.here, &unknown, &self.updating_there);
  }

  /// `true` once this computer is connected no more.
  async fn asked(&mut self, Asked { ask, answer }: Asked) -> Result<bool, LineError> {
    let mut is_over = false;
    let reply = match ask {
      Ask::Offer => self.offers().await?,
      Ask::TakeBack => {
        self.offer = None;
        self.line.say(OFFER, &[]).await?;
        Ok(Reply::Done)
      }
      Ask::Remove(id) => match id_of(&id) {
        Some(gone) => {
          let done = self.keeper.changes(|said| said.removes(&id));
          self.sends_away(gone).await?;
          self.greets_all().await?;
          done
        }
        None => Err(told!("device.not_there")),
      },
      Ask::Rename { device, name } => {
        let done = self.keeper.renames(&device, &name);
        self.greets_all().await?;
        done
      }
      Ask::LetsUse(lets_use) => {
        let done = self.keeper.lets_use(lets_use);
        if !lets_use {
          for (place, frame) in self.streams.end_theirs() {
            self.seals(place.device, false, STREAM, &frame).await?;
          }
        }
        done
      }
      Ask::Disconnect => {
        let done = self.keeper.disconnects();
        is_over = true;
        self.line.say(REMOVE, &[&self.own]).await?;
        done
      }
      Ask::Update {
        device,
        stops_everything,
        by_itself,
      } => {
        let wanted = Wanted {
          version: self.keeper.version.clone(),
          stops_everything,
          by_itself,
        };
        self.has_updated(&device, &wanted).await?
      }
      Ask::TryAgain | Ask::Follow => Ok(Reply::Done),
      Ask::Connect { .. } => Err(told!("device.connected_already")),
    };
    self.looks_for_unknown();
    self.shows();
    let _ = answer.send(reply);
    Ok(is_over)
  }

  async fn has_updated(&mut self, device: &str, wanted: &Wanted) -> Result<Result<Reply, Told>, LineError> {
    let id = id_of(device).filter(|id| matches!(self.ours.get(id), Some(Ours::Talks(_))));
    let Some(id) = id else {
      return Ok(Err(told!("device.offline")));
    };
    let wanted = serde_json::to_vec(wanted).map_err(|_| LineError::Unknown)?;
    self.seals(id, true, UPDATE, &wanted).await?;
    Ok(Ok(Reply::Done))
  }

  /// Only from another computer that may work with the runner here, which could run any command anyway.
  fn is_to_update(&self, id: Id, wanted: &[u8]) {
    let said = self.keeper.kept.said().filter(|said| said.lets_use);
    let is_computer = said
      .and_then(|said| said.device(&id))
      .is_some_and(|device| !device.is_phone);
    let Ok(wanted) = serde_json::from_slice::<Wanted>(wanted) else {
      return;
    };
    if let Gives::Computer { updates, .. } = &self.keeper.gives
      && is_computer
      && is_newer(&wanted.version, &self.keeper.version)
    {
      updates.to(wanted);
    }
  }

  async fn offers(&mut self) -> Result<Result<Reply, Told>, LineError> {
    let Some(relay) = self.keeper.kept.said().map(|said| said.relay.clone()) else {
      return Ok(Err(told!("device.not_connected")));
    };
    let (code, for_phone) = (code::to_paste()?, code::to_type()?);
    let until = SystemTime::now() + CODE_HOLDS;
    let offered = Offered {
      line: format!("{relay}/{code}"),
      for_phone: format!("{relay}/{for_phone}"),
      until: until.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64,
    };
    self.offer = Some(Offer {
      code,
      for_phone,
      tries_of_phones: 0,
      until: Instant::now() + CODE_HOLDS,
      guests: HashMap::new(),
    });
    self.line.say(OFFER, &[&[1]]).await?;
    Ok(Ok(Reply::Offered(offered)))
  }

  async fn lets_a_window_in(&mut self, id: Id, window: Way) -> Result<(), LineError> {
    if !self.here.contains(&id) {
      refuse_here(self.keeper.is_phone(), window, told!("device.offline"));
      return Ok(());
    }
    match self.ours.get_mut(&id) {
      Some(Ours::Talks(_)) => {
        let frame = self.streams.begins(id, window);
        self.seals(id, true, STREAM, &frame).await
      }
      Some(Ours::Shakes { windows, .. }) => {
        windows.push(window);
        Ok(())
      }
      None => self.begins_with(id, vec![window]).await,
    }
  }

  async fn begins_with(&mut self, id: Id, windows: Vec<Way>) -> Result<(), LineError> {
    let device = self.keeper.kept.said().and_then(|said| said.device(&id));
    let Some(there) = device.and_then(Device::public) else {
      return Ok(());
    };
    let mut opening = Box::new(Opening::again(&self.keys, &there, true)?);
    let first = opening.says()?;
    self.ours.insert(id, Ours::Shakes { opening, windows });
    self.line.say(PASS, &[&id, &[SHAKES], &first]).await
  }

  async fn hears(&mut self, heard: &[u8]) -> Result<(), LineError> {
    match heard.split_first() {
      Some((&PASS, rest)) => {
        let Some((id, rest)) = split::<16>(rest) else {
          return Ok(());
        };
        if rest == [LOST] {
          return self.is_lost_at(id).await;
        }
        let is_ours = matches!(rest.first(), Some(&(ANSWERS | SEALED_ANSWER)));
        let done = match is_ours {
          true => self.other_answers(id, rest).await,
          false => self.other_says(id, rest).await,
        };
        match done {
          Err(LineError::Unknown | LineError::Keys(_)) => {
            tracing::warn!("another device was cut off");
            self.forgets(id, is_ours);
            match is_ours {
              true => Ok(()),
              false => self.line.say(PASS, &[&id, &[LOST]]).await,
            }
          }
          done => done,
        }
      }
      Some((&GUEST_SAYS, rest)) => {
        let Some((guest, rest)) = split::<8>(rest) else {
          return Ok(());
        };
        match self.guest_says(guest, rest).await {
          Err(LineError::Unknown | LineError::Keys(_)) => {
            tracing::info!("a new device was refused");
            if let Some(offer) = &mut self.offer {
              offer.guests.remove(&guest);
            }
            Ok(())
          }
          done => done,
        }
      }
      Some((&LET_IN, rest)) => match split::<8>(rest) {
        Some((guest, _)) => self.guest_is_in(guest).await,
        None => Ok(()),
      },
      Some((&THERE, rest)) => match split::<16>(rest) {
        Some((id, [is_there])) => self.comes_or_goes(id, *is_there == 1).await,
        _ => Ok(()),
      },
      Some((&LISTED, rest)) => {
        let ids = rest.as_chunks::<16>().0;
        self.listed = ids.iter().take(MOST_HERE).copied().collect();
        self.removes_those_that_are_gone().await
      }
      _ => Ok(()),
    }
  }

  async fn is_lost_at(&mut self, id: Id) -> Result<(), LineError> {
    let before = self.ours.remove(&id);
    self.streams.forget(id, true);
    match before {
      Some(Ours::Talks(_)) => self.begins_with(id, Vec::new()).await,
      Some(Ours::Shakes { windows, .. }) => {
        self.strangers.insert(id);
        for window in windows {
          refuse_here(self.keeper.is_phone(), window, told!("device.offline"));
        }
        Ok(())
      }
      None => Ok(()),
    }
  }

  async fn comes_or_goes(&mut self, id: Id, is_there: bool) -> Result<(), LineError> {
    let is_gone = self
      .keeper
      .kept
      .said()
      .is_some_and(|said| said.gone.contains(&hex(&id)));
    if is_there && is_gone {
      return self.line.say(REMOVE, &[&id]).await;
    }
    if is_there && self.here.len() >= MOST_HERE {
      return Ok(());
    }
    if !is_there {
      self.updating_there.remove(&id);
    }
    let was_here = match is_there {
      true => !self.here.insert(id),
      false => self.here.remove(&id),
    };
    // One that comes anew has none of the old sessions. If it was not here before, its first words can have overtaken this.
    if was_here {
      self.forgets(id, true);
      self.forgets(id, false);
    }
    self.strangers.remove(&id);
    self.begins_with_all().await
  }

  /// One can have been said to be gone before the relay had it in its list, and then nobody would be shown it.
  async fn removes_those_that_are_gone(&mut self) -> Result<(), LineError> {
    let Some(said) = self.keeper.kept.said() else {
      return Ok(());
    };
    for id in self.listed.iter().filter(|id| said.gone.contains(&hex(id))) {
      self.line.say(REMOVE, &[id]).await?;
    }
    Ok(())
  }

  async fn begins_with_all(&mut self) -> Result<(), LineError> {
    let begins: Vec<Id> = self
      .here
      .iter()
      .filter(|id| !self.ours.contains_key(*id) && !self.strangers.contains(*id))
      .copied()
      .collect();
    for id in begins {
      self.begins_with(id, Vec::new()).await?;
    }
    Ok(())
  }

  fn forgets(&mut self, id: Id, is_ours: bool) {
    self.streams.forget(id, is_ours);
    match is_ours {
      true => drop(self.ours.remove(&id)),
      false => drop(self.theirs.remove(&id)),
    }
  }

  /// It hears of it from us as well, for the word of the relay alone is not enough for it to delete what it has. The relay
  /// removes it first, so that it can't hold this up.
  async fn sends_away(&mut self, id: Id) -> Result<(), LineError> {
    let farewell = self.farewell(id).unwrap_or_default();
    self.here.remove(&id);
    self.forgets(id, true);
    self.forgets(id, false);
    self.line.say(REMOVE, &[&id, &farewell]).await
  }

  fn farewell(&mut self, id: Id) -> Option<Vec<u8>> {
    let Some(Ours::Talks(session)) = self.ours.get_mut(&id) else {
      return None;
    };
    let hello = serde_json::to_vec(&Hello::farewell(&id)).ok()?;
    let sealed = session.seal(&[&[HELLO], &hello[..]].concat()).ok()?;
    // Longer ones are cut in pieces, and this is a short one.
    let [piece] = &sealed[..] else { return None };
    Some([&[SEALED], &piece[..]].concat())
  }

  async fn guest_says(&mut self, guest: [u8; 8], says: &[u8]) -> Result<(), LineError> {
    let offer = self.offer.as_mut().filter(|offer| offer.until > Instant::now());
    let offer = offer.ok_or(LineError::Unknown)?;
    if !offer.guests.contains_key(&guest) {
      let begins = offer.begins(says.starts_with(&OF_A_PHONE))?;
      offer.guests.insert(guest, begins);
    }
    let Some((_, Guest::Comes { is_phone, lets_in })) = offer.guests.get_mut(&guest) else {
      return Err(LineError::Unknown);
    };
    let is_phone = *is_phone;
    let code = if is_phone { &offer.for_phone } else { &offer.code };
    match lets_in.hears(code, &self.keys, says)? {
      Then::Say(says) => self.line.say(GUEST_SAYS, &[&guest, &says]).await,
      Then::In { last, session, new } => {
        let device = Device::new(&new, is_phone);
        let saved = Guest::Saved { last, session, device };
        offer.guests.insert(guest, (Instant::now(), saved));
        self.line.say(LET_IN, &[&guest, &new.to_bytes()]).await
      }
    }
  }

  async fn guest_is_in(&mut self, guest: [u8; 8]) -> Result<(), LineError> {
    let saved = self.offer.take().and_then(|mut offer| offer.guests.remove(&guest));
    let Some((
      _,
      Guest::Saved {
        last,
        mut session,
        device,
      },
    )) = saved
    else {
      return Ok(());
    };
    // Before it hears that it is in, for it comes at once then.
    if self.keeper.changes(|said| said.devices.push(device)).is_err() {
      tracing::error!("a new device is not kept");
    }
    self.line.say(GUEST_SAYS, &[&guest, &last]).await?;
    let relay_key = self.keeper.kept.said().and_then(|said| said.relay_key());
    let welcome = Welcome {
      relay: relay_key.map(|key| STANDARD.encode(key.to_bytes())).unwrap_or_default(),
    };
    let welcome = serde_json::to_vec(&welcome).map_err(|_| LineError::Unknown)?;
    for piece in session.seal(&welcome)? {
      self.line.say(GUEST_SAYS, &[&guest, &piece]).await?;
    }
    self.greets_all().await
  }

  async fn other_answers(&mut self, id: Id, says: &[u8]) -> Result<(), LineError> {
    match (says.split_first(), self.ours.remove(&id)) {
      (Some((&ANSWERS, answer)), Some(Ours::Shakes { mut opening, windows })) => {
        opening.hears(answer)?;
        self.ours.insert(id, Ours::Talks(Box::new(opening.done()?)));
        self.greets(id).await?;
        for window in windows {
          let frame = self.streams.begins(id, window);
          self.seals(id, true, STREAM, &frame).await?;
        }
        Ok(())
      }
      (Some((&SEALED_ANSWER, sealed)), Some(Ours::Talks(mut session))) => {
        let text = session.open(sealed)?;
        self.ours.insert(id, Ours::Talks(session));
        let Some(text) = text else { return Ok(()) };
        let frame = text.strip_prefix(&[STREAM]).ok_or(LineError::Unknown)?;
        let nobody = None::<fn() -> Ready<Way>>;
        self.heard_of_stream(id, true, frame, nobody)
      }
      _ => Err(LineError::Unknown),
    }
  }

  async fn other_says(&mut self, id: Id, says: &[u8]) -> Result<(), LineError> {
    match says.split_first() {
      Some((&SHAKES, first)) => {
        let device = self.keeper.kept.said().and_then(|said| said.device(&id));
        let there = device.and_then(Device::public).ok_or(LineError::Unknown)?;
        let mut opening = Opening::again(&self.keys, &there, false)?;
        opening.hears(first)?;
        let answer = opening.says()?;
        self.forgets(id, false);
        self.theirs.insert(id, opening.done()?);
        self.line.say(PASS, &[&id, &[ANSWERS], &answer]).await?;
        self.strangers.remove(&id);
        self.begins_with_all().await
      }
      Some((&SEALED, sealed)) => {
        let session = self.theirs.get_mut(&id).ok_or(LineError::Unknown)?;
        let Some(text) = session.open(sealed)? else {
          return Ok(());
        };
        match text.split_first() {
          Some((&HELLO, hello)) => {
            let hello = serde_json::from_slice(hello).map_err(|_| LineError::Unknown)?;
            self.is_greeted(id, hello).await
          }
          Some((&UPDATE, wanted)) => {
            self.is_to_update(id, wanted);
            Ok(())
          }
          Some((&STREAM, frame)) => {
            let said = self.keeper.kept.said();
            let is_given = said.is_some_and(|said| said.lets_use);
            let device = said.and_then(|said| said.device(&id));
            let is_phone = device.is_none_or(|device| device.is_phone);
            let name = device.map_or("", |device| &device.name);
            let refuses = if is_phone {
              refusing::<Phone>
            } else {
              refusing::<Messages>
            };
            let runner = match &self.keeper.gives {
              _ if !is_given => None,
              Gives::Computer { phones, .. } if is_phone => Some(phones(name)),
              Gives::Computer { runner, .. } => Some(runner.clone()),
              Gives::Nothing => None,
            };
            let opens = move || async move {
              let Some(runner) = runner else {
                return refuses(told!("device.not_let"));
              };
              runner.reach().await.unwrap_or_else(|error| refuses(error.told()))
            };
            self.heard_of_stream(id, false, frame, Some(opens))
          }
          _ => Err(LineError::Unknown),
        }
      }
      _ => Err(LineError::Unknown),
    }
  }

  fn heard_of_stream<F>(
    &mut self,
    id: Id,
    is_ours: bool,
    frame: &[u8],
    opens: Option<impl FnOnce() -> F>,
  ) -> Result<(), LineError>
  where
    F: Future<Output = Way> + Send + 'static,
  {
    let heard = self.streams.hears(id, is_ours, frame, opens);
    heard.map_err(|_| LineError::Unknown)
  }

  async fn greets_all(&mut self) -> Result<(), LineError> {
    let all: Vec<Id> = self.ours.keys().copied().collect();
    for id in all {
      self.greets(id).await?;
    }
    Ok(())
  }

  async fn greets(&mut self, id: Id) -> Result<(), LineError> {
    let Some(said) = self.keeper.kept.said() else {
      return Ok(());
    };
    let hello = match self.keeper.is_phone() {
      true => Hello::of_a_phone(said),
      false => {
        let updating = self.updating.as_ref().map(|updating| updating.borrow().clone());
        Hello::of(said, updating.unwrap_or_default())
      }
    };
    let hello = serde_json::to_vec(&hello).map_err(|_| LineError::Unknown)?;
    self.seals(id, true, HELLO, &hello).await
  }

  /// What is new to us here goes on to the others. It ends, for a device that is gone never comes back with the same keys.
  async fn is_greeted(&mut self, from: Id, hello: Hello) -> Result<(), LineError> {
    let Some(said) = self.keeper.kept.said() else {
      return Ok(());
    };
    // A lost phone must not disconnect the computers.
    let is_phone = said.device(&from).is_none_or(|device| device.is_phone);
    if !is_phone && hello.has_removed(&self.own) {
      return Err(LineError::Removed);
    }
    if !is_phone {
      self.updating_there.insert(from, hello.updating.clone());
    }
    let mut now = said.clone();
    let gone = hello.goes_into(from, self.own, &mut now);
    let is_changed = now.devices != said.devices || now.gone != said.gone;
    if !is_changed {
      return Ok(());
    }
    if self.keeper.changes(|said| *said = now).is_err() {
      tracing::error!("the list of devices is not kept");
    }
    for id in gone {
      self.sends_away(id).await?;
    }
    self.begins_with_all().await?;
    self.greets_all().await
  }

  async fn seals(&mut self, id: Id, is_ours: bool, what: u8, text: &[u8]) -> Result<(), LineError> {
    let (kind, session) = match is_ours {
      true => match self.ours.get_mut(&id) {
        Some(Ours::Talks(session)) => (SEALED, &mut **session),
        _ => return Ok(()),
      },
      false => match self.theirs.get_mut(&id) {
        Some(session) => (SEALED_ANSWER, session),
        None => return Ok(()),
      },
    };
    for piece in session.seal(&[&[what], text].concat())? {
      self.line.say(PASS, &[&id, &[kind], &piece]).await?;
    }
    Ok(())
  }
}

async fn changes(updating: &mut Option<watch::Receiver<Updating>>) {
  let has_changed = match updating {
    Some(updating) => updating.changed().await.is_ok(),
    None => false,
  };
  if !has_changed {
    std::future::pending().await
  }
}

async fn ends(at: Option<Instant>) {
  match at {
    Some(at) => tokio::time::sleep_until(at.into()).await,
    None => std::future::pending().await,
  }
}
