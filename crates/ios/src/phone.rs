use std::collections::{BTreeSet, HashMap};
use std::ops::Deref;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use lurq::core::Signal;
use simpleharness_link::chat::ChatId;
use simpleharness_link::devices::{self, Line, Relay, Source, Stands};
use simpleharness_link::phone::Project;
use simpleharness_link::told::Told;
use simpleharness_ui::signals::set;
use tokio::sync::watch;
use tokio_util::task::AbortOnDropHandle;

use crate::around::Around;
use crate::computer::{Computer, Said};
use crate::live::Here;

/// How the iPhone gets to a [`Phone`] and loses it again.
#[derive(Clone)]
pub struct Connection(Arc<Connecting>);

pub struct Connecting {
  pub around: Around,
  pub phone: Signal<Option<Phone>>,
  /// What is typed.
  pub line: Signal<String>,
  pub tries: Signal<Attempt>,
  pub refused: Signal<Option<Refusal>>,
  /// Another device has taken this one out of the list of that relay.
  pub removed_from: Signal<Option<String>>,
  /// Why it could not be disconnected.
  pub trouble: Signal<Option<Told>>,
  /// Counts the attempts and what gives them up.
  number: AtomicU64,
  in_flight: Mutex<Option<u64>>,
  one_at_a_time: tokio::sync::Mutex<()>,
  hears: OnceLock<AbortOnDropHandle<()>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Attempt {
  pub line: String,
  pub relay: String,
  pub is_typed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
  NoLine,
  Code,
  Relay(String),
  Other(Told),
}

impl Refusal {
  fn of(why: Told, relay: &str) -> Self {
    match &*why.key {
      "device.no_line" => Self::NoLine,
      "device.code_refused" | "device.code_for_a_computer" | "device.from_the_log" => Self::Code,
      "device.not_reached" => Self::Relay(relay.to_owned()),
      _ => Self::Other(why),
    }
  }
}

impl PartialEq for Connection {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

impl Deref for Connection {
  type Target = Connecting;

  fn deref(&self) -> &Connecting {
    &self.0
  }
}

impl Connection {
  pub fn new(around: Around) -> Self {
    let own = Self(Arc::new(Connecting {
      around: around.clone(),
      phone: Signal::new(None),
      line: Signal::new(String::new()),
      tries: Signal::new(Attempt::default()),
      refused: Signal::new(None),
      removed_from: Signal::new(None),
      trouble: Signal::new(None),
      number: AtomicU64::new(0),
      in_flight: Mutex::default(),
      one_at_a_time: tokio::sync::Mutex::new(()),
      hears: OnceLock::new(),
    }));
    let (says, mut said) = watch::channel(Stands::default());
    around
      .reaches
      .follow(Box::new(move |stands| says.send(stands.clone()).is_ok()));
    // Before the first picture, or it would show for a moment that there is no connection.
    let first = said.borrow_and_update().clone();
    own.hears(&first);
    let weak = Arc::downgrade(&own.0);
    let hears = around.runtime.spawn(async move {
      while said.changed().await.is_ok() {
        let stands = said.borrow_and_update().clone();
        let Some(own) = weak.upgrade() else { return };
        Self(own).hears(&stands);
      }
    });
    let _ = own.hears.set(AbortOnDropHandle::new(hears));
    own
  }

  fn hears(&self, stands: &Stands) {
    let Some(relay) = &stands.relay else {
      set(&self.removed_from, stands.removed_from.clone());
      if self.phone.with_untracked(Option::is_some) {
        self.phone.set(None);
        self.around.kept.keeps_only(&BTreeSet::new());
      }
      return;
    };
    let given_up = self
      .in_flight()
      .is_some_and(|number| number != self.number.load(Ordering::Relaxed));
    if given_up {
      return;
    }
    let phone = self.phone.get_untracked();
    let is_new = phone.is_none();
    let phone = phone.unwrap_or_else(|| Phone::new(self.clone(), relay));
    phone.hears(relay, stands);
    if is_new {
      set(&self.line, String::new());
      self.phone.set(Some(phone));
    }
  }

  fn in_flight(&self) -> Option<u64> {
    *self.in_flight.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn flies(&self, number: Option<u64>) {
    *self.in_flight.lock().unwrap_or_else(PoisonError::into_inner) = number;
  }

  pub fn takes_typed(&self) {
    self.takes(self.line.get_untracked(), true);
  }

  pub fn takes_scanned(&self, line: &str) {
    self.takes(line.to_owned(), false);
  }

  pub fn takes_the_same_again(&self) {
    let Attempt { line, is_typed, .. } = self.tries.get_untracked();
    self.takes(line, is_typed);
  }

  fn takes(&self, line: String, is_typed: bool) {
    let line = line.trim().to_owned();
    let relay = relay_of(&line).unwrap_or_default().to_owned();
    let number = self.number.fetch_add(1, Ordering::Relaxed) + 1;
    set(&self.refused, None);
    self.tries.set(Attempt {
      line: line.clone(),
      relay: relay.clone(),
      is_typed,
    });
    if relay.is_empty() {
      self.refused.set(Some(Refusal::NoLine));
      return;
    }
    let own = self.clone();
    self.around.spawn(async move {
      let _alone = own.one_at_a_time.lock().await;
      let is_wanted = || own.number.load(Ordering::Relaxed) == number;
      if !is_wanted() {
        return;
      }
      own.flies(Some(number));
      let connect = devices::Ask::Connect {
        line,
        name: String::new(),
        from: Source::Computer,
      };
      let connected = own.around.reaches.ask(connect).await;
      match connected {
        Ok(_) if !is_wanted() => {
          let given_back = own.around.reaches.ask(devices::Ask::Disconnect).await;
          if let Err(why) = given_back {
            tracing::warn!(%why, "a connection that was given up stays");
          }
        }
        Ok(_) => {}
        Err(why) if is_wanted() => own.refused.set(Some(Refusal::of(why, &relay))),
        Err(_) => {}
      }
      own.flies(None);
    });
  }

  /// The number of the last attempt.
  pub fn attempt(&self) -> u64 {
    self.number.load(Ordering::Relaxed)
  }

  /// Does nothing if another one has begun since.
  pub fn gives_up(&self, attempt: u64) {
    let _ = self
      .number
      .compare_exchange(attempt, attempt + 1, Ordering::Relaxed, Ordering::Relaxed);
  }

  pub fn disconnects(&self) {
    let own = self.clone();
    set(&self.trouble, None);
    self.around.spawn(async move {
      if let Err(why) = own.around.reaches.ask(devices::Ask::Disconnect).await {
        own.trouble.set(Some(why));
      }
    });
  }
}

/// `None` for what can't be a line of "Add device".
pub fn relay_of(line: &str) -> Option<&str> {
  let line = line.trim();
  let line = line.strip_prefix("https://").unwrap_or(line);
  let (relay, code) = line.rsplit_once('/')?;
  let is_one = !relay.is_empty() && !relay.contains([' ', '/']) && !code.is_empty() && !code.contains(' ');
  is_one.then_some(relay)
}

/// All that the screens share while the iPhone is connected.
#[derive(Clone)]
pub struct Phone(Arc<Shared>);

pub struct Shared {
  pub connection: Connection,
  pub relay: String,
  pub line: Signal<Line>,
  pub computers: Signal<Arc<Vec<Computer>>>,
  /// Dropped with the connection, which ends the talk with each computer.
  talks: Mutex<HashMap<String, AbortOnDropHandle<()>>>,
}

/// A project that may stand on several computers.
#[derive(Clone, PartialEq)]
pub struct Everywhere {
  pub name: String,
  pub on: Vec<(Computer, Project)>,
}

impl PartialEq for Phone {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

impl Deref for Phone {
  type Target = Shared;

  fn deref(&self) -> &Shared {
    &self.0
  }
}

impl Phone {
  fn new(connection: Connection, relay: &Relay) -> Self {
    Self(Arc::new(Shared {
      connection,
      relay: relay.address.clone(),
      line: Signal::new(relay.line),
      computers: Signal::new(Arc::default()),
      talks: Mutex::default(),
    }))
  }

  pub fn around(&self) -> &Around {
    &self.connection.around
  }

  fn hears(&self, relay: &Relay, stands: &Stands) {
    set(&self.line, relay.line);
    // One that has not told its name yet has told nothing of its chats either.
    let said = stands
      .devices
      .iter()
      .filter(|device| device.is_known && !device.is_phone && !device.name.is_empty());
    let said: Vec<_> = said.collect();
    let before = self.computers.get_untracked();
    let computers: Vec<Computer> = said
      .iter()
      .map(|device| {
        let known = before.iter().find(|computer| computer.id == device.id);
        let computer = known.cloned().unwrap_or_else(|| self.meets(&device.id, &device.name));
        set(&computer.name, device.name.clone());
        computer.is_said_to_be(match relay.line {
          Line::Connected if device.is_here => Said::Here,
          Line::Connecting => Said::Nothing,
          Line::Connected | Line::NotReached | Line::NotIn => Said::Away,
        });
        computer
      })
      .collect();
    let ids: BTreeSet<&str> = said.iter().map(|device| &*device.id).collect();
    self.talks().retain(|id, _| ids.contains(&**id));
    self.around().kept.keeps_only(&ids);
    if *before != computers {
      self.computers.set(Arc::new(computers));
    }
  }

  fn talks(&self) -> std::sync::MutexGuard<'_, HashMap<String, AbortOnDropHandle<()>>> {
    self.talks.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn meets(&self, id: &str, name: &str) -> Computer {
    let computer = Computer::new(self.around().clone(), id.to_owned(), name.to_owned());
    let talks = self.around().runtime.spawn(computer.clone().keeps_in_touch());
    self.talks().insert(id.to_owned(), AbortOnDropHandle::new(talks));
    computer
  }

  /// The relay and all computers, without waiting for the next attempt.
  pub fn tries_again(&self) {
    let asked = self.around().reaches.ask(devices::Ask::TryAgain);
    self.around().spawn(async move { drop(asked.await) });
    for computer in &*self.computers.get_untracked() {
      computer.tries_again();
    }
  }

  pub fn computer(&self, id: &str) -> Option<Computer> {
    self
      .computers
      .with(|all| all.iter().find(|computer| computer.id == id).cloned())
  }

  /// All that have been told, by their name.
  pub fn projects(&self) -> Vec<Everywhere> {
    let mut all: Vec<Everywhere> = Vec::new();
    for computer in &*self.computers.get() {
      for project in &*computer.projects.get() {
        let there = (computer.clone(), project.clone());
        match all.iter_mut().find(|of| of.name == project.name) {
          Some(known) => known.on.push(there),
          None => all.push(Everywhere {
            name: project.name.clone(),
            on: vec![there],
          }),
        }
      }
    }
    all
  }

  pub fn here(&self, computer: &Computer, chat: ChatId) -> Here {
    Here {
      phone: self.clone(),
      computer: computer.clone(),
      live: computer.live(chat),
    }
  }
}
