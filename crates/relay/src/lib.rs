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

use connection::TAKES_WITHIN;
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
  added: Vec<Instant>,
  next: u64,
}

pub(crate) struct Here {
  pub number: u64,
  pub to: Sender,
  /// Its queue was full then, and has not been half empty since.
  full_since: Option<Instant>,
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

  /// For whoever has lost all devices, or has one among them that keeps the others out. The next code comes by itself.
  pub fn starts_over(&self) -> std::io::Result<()> {
    let mut state = self.state();
    let ids: Vec<Id> = state.list.ids().collect();
    let mut saved = Ok(());
    for id in &ids {
      saved = state.list.remove(id);
    }
    for (_, here) in state.here.drain() {
      let _ = here.to.try_send(message(NO, &[NOT_IN.as_bytes()]));
    }
    state.guests.clear();
    state.added.clear();
    (state.first, state.offer) = (None, None);
    println!("all {} devices were removed", ids.len());
    saved
  }

  /// The line for the log, whenever a new code is due: only while nobody is in the list.
  pub fn new_first_code(&self) -> Option<String> {
    let mut state = self.state();
    if !state.list.is_empty() {
      state.first = None;
      return None;
    }
    if state.first.as_ref().is_some_and(|code| code.until > Instant::now()) {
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

  /// `by` is a device, or nobody for the code of the log.
  pub fn let_in(&self, by: Option<&Id>, new: &Public) -> std::io::Result<()> {
    let mut state = self.state();
    if by.is_some_and(|by| state.list.get(by).is_none()) {
      return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    if state.list.get(&new.id()).is_some() {
      return Ok(());
    }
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
    (state.first, state.offer) = (None, None);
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
    let here = Here {
      number,
      to,
      full_since: None,
    };
    state.here.insert(id, here);
    tell_others(&state, &id, 1);
    Some((number, others))
  }

  /// Whoever talks to one that takes little is held up by it, and so is what they say to others behind that, such as that it was
  /// removed. So it has only so long in all, and not for each message.
  pub(crate) fn takes_until(&self, id: &Id) -> Option<(u64, Sender, Instant)> {
    let mut state = self.state();
    let here = state.here.get_mut(id)?;
    if here.to.capacity() > here.to.max_capacity() / 2 {
      here.full_since = None;
    }
    if here.to.capacity() == 0 {
      here.full_since.get_or_insert_with(Instant::now);
    }
    let until = here.full_since.unwrap_or_else(Instant::now) + TAKES_WITHIN;
    Some((here.number, here.to.clone(), until))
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

#[cfg(test)]
mod tests {
  #![allow(clippy::unwrap_used)]

  use super::*;

  #[test]
  fn device_that_takes_a_little_now_and_then_has_no_more_time_for_it() {
    let folder = tempfile::tempdir().unwrap();
    let keys = Keys::new().unwrap();
    let relay = Relay::new("relay.example".into(), List::load(folder.path()).unwrap(), keys);
    let slow = Keys::new().unwrap().public();
    relay.let_in(None, &slow).unwrap();
    let (to, mut queue) = mpsc::channel(8);
    relay.comes(slow.id(), to.clone()).unwrap();
    let fills = || while to.try_send(Vec::new()).is_ok() {};
    let until = || {
      std::thread::sleep(Duration::from_millis(20));
      relay.takes_until(&slow.id()).unwrap().2
    };
    fills();
    let first = until();
    queue.try_recv().unwrap();
    assert_eq!(until(), first);
    fills();
    assert_eq!(until(), first);
    (0..5).for_each(|_| drop(queue.try_recv().unwrap()));
    assert!(until() > first, "it has caught up");
  }
}
