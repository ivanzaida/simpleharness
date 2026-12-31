//! Passes on what devices in its list say to each other, and can read none of it.

mod connection;
pub mod list;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use axum::Router;
use axum::routing::get;
use simpleharness_sealed::code;
use simpleharness_sealed::keys::{Keys, Public};
use simpleharness_sealed::wire::{GUEST, Id, LISTED, NO, NOT_IN, PASS, THERE, message};
use tokio::sync::{Semaphore, mpsc};

use list::List;

pub const CONNECTIONS: usize = 200;
pub const CODE_HOLDS: Duration = Duration::from_secs(600);
/// A device that means harm could let in and remove made-up ones without an end, and each is kept.
const NEW_IN_AN_HOUR: usize = 10;
const HOUR: Duration = Duration::from_secs(3600);

pub type Sender = mpsc::Sender<Vec<u8>>;
pub type Guest = [u8; GUEST];

pub struct Relay {
  pub(crate) name: String,
  pub(crate) keys: Keys,
  pub(crate) room: Arc<Semaphore>,
  state: Mutex<State>,
}

pub(crate) struct State {
  pub list: List,
  pub here: HashMap<Id, Here>,
  pub guests: HashMap<Guest, Waits>,
  pub first: Option<Code>,
  pub offer: Option<Offer>,
  is_code_wanted: bool,
  added: Vec<Instant>,
  next: u64,
}

pub(crate) struct Here {
  pub number: u64,
  pub to: Sender,
}

pub(crate) struct Waits {
  pub to: Sender,
  pub answers: Id,
  pub is_let_in: bool,
}

#[derive(Clone)]
pub(crate) struct Code {
  pub words: String,
  pub until: Instant,
}

pub(crate) struct Offer {
  pub by: Id,
  pub until: Instant,
}

/// Who answers a new device.
pub(crate) enum Answers {
  Us(String),
  Device(Id, Sender),
}

impl Relay {
  pub fn new(name: String, list: List, keys: Keys) -> Arc<Self> {
    Arc::new(Self {
      name,
      keys,
      room: Arc::new(Semaphore::new(CONNECTIONS)),
      state: Mutex::new(State {
        list,
        here: HashMap::new(),
        guests: HashMap::new(),
        first: None,
        offer: None,
        is_code_wanted: false,
        added: Vec::new(),
        next: 0,
      }),
    })
  }

  pub(crate) fn state(&self) -> MutexGuard<'_, State> {
    self.state.lock().unwrap_or_else(PoisonError::into_inner)
  }

  pub fn router(self: &Arc<Self>) -> Router {
    Router::new()
      .route("/connect", get(connection::connect))
      .route("/health", get(|| async { "ok" }))
      .with_state(self.clone())
  }

  /// Also while others are in the list: for whoever has lost all devices.
  pub fn wants_a_code(&self) {
    let mut state = self.state();
    (state.first, state.is_code_wanted) = (None, true);
  }

  /// The line for the log, whenever a new code is due: while nobody is in the list, and once if somebody wants it.
  pub fn new_first_code(&self) -> Option<String> {
    let mut state = self.state();
    if state.first.as_ref().is_some_and(|code| code.until > Instant::now()) {
      return None;
    }
    let is_wanted = std::mem::take(&mut state.is_code_wanted);
    if !state.list.is_empty() && !is_wanted {
      state.first = None;
      return None;
    }
    let words = code::for_the_log().ok()?;
    state.first = Some(Code {
      words: words.clone(),
      until: Instant::now() + CODE_HOLDS,
    });
    Some(format!("{}/{words}", self.name))
  }

  /// Wrong codes are not counted, or any stranger could use a code up. Nobody guesses a long one, and whoever makes a short one
  /// has to count.
  pub(crate) fn who_answers(&self) -> Option<Answers> {
    let state = self.state();
    let now = Instant::now();
    if let Some(offer) = state.offer.as_ref().filter(|offer| offer.until > now) {
      let device = state.here.get(&offer.by)?;
      return Some(Answers::Device(offer.by, device.to.clone()));
    }
    let code = state.first.as_ref().filter(|code| code.until > now)?;
    Some(Answers::Us(code.words.clone()))
  }

  /// Its connection ends with the last sender of its queue, which is the one in here. The farewell comes from the device that
  /// removes it, and never holds this up.
  pub(crate) fn remove(&self, id: &Id, by: &Id, farewell: &[u8]) -> std::io::Result<()> {
    let mut state = self.state();
    let was_in = state.list.get(id).is_some();
    let saved = state.list.remove(id);
    state.offer.take_if(|offer| offer.by == *id);
    if let Some(here) = state.here.remove(id) {
      if !farewell.is_empty() {
        let _ = here.to.try_send(message(PASS, &[by, farewell]));
      }
      let _ = here.to.try_send(message(NO, &[NOT_IN.as_bytes()]));
      tell_others(&state, id, 0);
    }
    if was_in {
      tell_the_list(&state);
      println!("a device was removed, {} are left", state.list.len());
    }
    if let Err(error) = &saved {
      eprintln!("this can't be saved, and holds only until the relay ends: {error}");
    }
    saved
  }

  pub(crate) fn let_in(&self, new: &Public) -> std::io::Result<()> {
    let mut state = self.state();
    state.added.retain(|added| added.elapsed() < HOUR);
    if state.added.len() >= NEW_IN_AN_HOUR {
      eprintln!("no more devices are added within this hour");
      return Err(std::io::ErrorKind::QuotaExceeded.into());
    }
    if let Err(error) = state.list.add(new) {
      eprintln!("a new device can't be added: {error}");
      return Err(error);
    }
    state.added.push(Instant::now());
    (state.first, state.offer, state.is_code_wanted) = (None, None, false);
    tell_the_list(&state);
    println!("a device was added, {} in all", state.list.len());
    Ok(())
  }

  /// A newer connection of the same device takes the place of the older one, whose queue closes with that. `None` if it was
  /// removed while it proved its keys.
  pub(crate) fn comes(&self, id: Id, to: Sender) -> Option<(u64, Vec<Id>)> {
    let mut state = self.state();
    state.list.get(&id)?;
    state.next += 1;
    let number = state.next;
    let others: Vec<Id> = state.here.keys().filter(|other| **other != id).copied().collect();
    let _ = to.try_send(listed(&state));
    state.here.insert(id, Here { number, to });
    tell_others(&state, &id, 1);
    Some((number, others))
  }

  pub(crate) fn goes(&self, id: Id, number: u64) {
    let mut state = self.state();
    if state.here.get(&id).is_some_and(|here| here.number == number) {
      state.here.remove(&id);
      tell_others(&state, &id, 0);
    }
  }
}

fn listed(state: &State) -> Vec<u8> {
  message(LISTED, &[&state.list.ids().flatten().collect::<Vec<u8>>()])
}

fn tell_the_list(state: &State) {
  for here in state.here.values() {
    let _ = here.to.try_send(listed(state));
  }
}

fn tell_others(state: &State, id: &Id, is_there: u8) {
  for (other, here) in &state.here {
    if other != id {
      let _ = here.to.try_send(message(THERE, &[id, &[is_there]]));
    }
  }
}
