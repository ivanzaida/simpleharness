use std::collections::{HashMap, HashSet};
use std::io;
use std::path::PathBuf;
use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use simpleharness_link::devices::{self, Ask, Line as LineIs, Reply, Source, Stands, Updating};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_sealed::code;
use simpleharness_sealed::wire::Id;
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep_until};

use crate::joins::{is_for_a_phone, joins, split};
use crate::kept::{Device, Kept, Said, hex};
use crate::line::{Line, LineError};
use crate::talking::{Ended, Talking};
use crate::{Asked, Doors, Gives, Remote, Safe, Shown, refuse_here};

/// At once, then a little later each time, and every minute in the end.
const AGAIN: [u64; 7] = [0, 1, 2, 5, 10, 30, 60];
const LONGEST_NAME: usize = 60;

pub struct Means {
  pub folder: PathBuf,
  pub safe: Arc<dyn Safe>,
  pub gives: Gives,
  pub doors: Box<dyn Doors>,
  /// Told at the start and with every change whether this device is there for the others.
  pub is_there: Box<dyn Fn(bool) + Send>,
  /// As long as the person has not chosen another one.
  pub name: String,
  pub version: String,
}

pub struct Keeper {
  pub(super) kept: Kept,
  pub(super) gives: Gives,
  pub(super) shown: Arc<Shown>,
  pub(super) asked: mpsc::Receiver<Asked>,
  pub(super) doors: Box<dyn Doors>,
  is_there: Box<dyn Fn(bool) + Send>,
  name: String,
  pub(super) version: String,
  removed_from: Option<String>,
  /// While this computer is not at the relay.
  line_is: LineIs,
}

enum Connects {
  To(Box<Line>),
  NotReached,
  NotIn,
  /// The person has disconnected this computer meanwhile.
  NoMore,
}

impl Keeper {
  pub fn new(means: Means) -> io::Result<(Self, Arc<Remote>)> {
    let Means {
      folder,
      safe,
      gives,
      doors,
      is_there,
      name,
      version,
    } = means;
    let (asks, asked) = mpsc::channel(8);
    let shown = Arc::new(Shown::default());
    let keeper = Self {
      kept: Kept::load(folder, safe)?,
      gives,
      shown: shown.clone(),
      asked,
      doors,
      is_there,
      name,
      version,
      removed_from: None,
      line_is: LineIs::Connecting,
    };
    // Before the first window can ask: it would otherwise see for a moment that there is no relay.
    keeper.shows_nobody_here();
    Ok((keeper, Arc::new(Remote { asks, shown })))
  }

  pub async fn keep(mut self) {
    // The app can lie elsewhere now, or was installed again.
    if let Some(said) = self.kept.said() {
      (self.is_there)(said.lets_use);
    }
    let mut tries = 0;
    loop {
      self.follows_the_list();
      self.shows_nobody_here();
      let Some(said) = self.kept.said().cloned() else {
        (self.line_is, tries) = (LineIs::Connecting, 0);
        self.while_alone().await;
        continue;
      };
      match self.connects(&said).await {
        Connects::To(line) => {
          (self.line_is, tries) = (LineIs::Connecting, 0);
          let ended = match self.kept.own_keys() {
            Ok(Some(keys)) => Talking::new(&mut self, keys, *line).talks().await,
            _ => Ended::Lost,
          };
          self.shown.carries(false);
          match ended {
            Ended::Removed => self.is_removed(&said),
            Ended::NotIn => self.line_is = LineIs::NotIn,
            Ended::Lost | Ended::Disconnected => {}
          }
        }
        Connects::NotReached => self.line_is = LineIs::NotReached,
        Connects::NotIn => self.line_is = LineIs::NotIn,
        Connects::NoMore => {}
      }
      if self.kept.said().is_some() {
        self.shows_nobody_here();
        let time = Duration::from_secs(AGAIN[tries.min(AGAIN.len() - 1)]);
        tries = if self.waits(time).await { tries + 1 } else { 0 };
      }
    }
  }

  pub(super) fn follows_the_list(&mut self) {
    let devices = self.kept.said().map(|said| said.devices.as_slice()).unwrap_or_default();
    let computers = devices.iter().filter(|device| !device.is_phone);
    let ids: Vec<Id> = computers.filter_map(Device::id).collect();
    self.doors.are_for(&ids);
  }

  fn shows_nobody_here(&self) {
    self.shows(self.line_is, &HashSet::new(), &[], &HashMap::new());
  }

  pub(super) fn is_phone(&self) -> bool {
    matches!(self.gives, Gives::Nothing)
  }

  fn why_away(&self) -> Told {
    match self.line_is {
      LineIs::NotIn => told!("device.not_in"),
      _ => told!("device.relay_away"),
    }
  }

  pub(super) fn shows(&self, line: LineIs, here: &HashSet<Id>, unknown: &[Id], updating: &HashMap<Id, Updating>) {
    let stands = match self.kept.said() {
      Some(said) => Stands {
        relay: Some(devices::Relay {
          address: said.relay.clone(),
          line,
        }),
        name: said.name.clone(),
        lets_use: said.lets_use,
        devices: listed(said, here, unknown, updating),
        removed_from: None,
      },
      None => Stands {
        name: self.name.clone(),
        removed_from: self.removed_from.clone(),
        ..Stands::default()
      },
    };
    self.shown.show(stands);
  }

  pub(super) fn changes(&mut self, change: impl FnOnce(&mut Said)) -> Result<Reply, Told> {
    let changed = self.kept.change(change);
    self.follows_the_list();
    changed.map(|()| Reply::Done).map_err(not_kept)
  }

  pub(super) fn lets_use(&mut self, lets_use: bool) -> Result<Reply, Told> {
    let done = self.changes(|said| said.lets_use = lets_use);
    (self.is_there)(lets_use);
    done
  }

  pub(super) fn renames(&mut self, device: &str, name: &str) -> Result<Reply, Told> {
    match short(name) {
      name if name.is_empty() => Ok(Reply::Done),
      name => self.changes(|said| said.renames(device, name)),
    }
  }

  pub(super) fn disconnects(&mut self) -> Result<Reply, Told> {
    (self.is_there)(false);
    self.kept.forget().map(|()| Reply::Done).map_err(not_kept)
  }

  fn is_removed(&mut self, said: &Said) {
    tracing::info!("this computer was removed");
    self.removed_from = Some(said.relay.clone());
    if self.disconnects().is_err() {
      tracing::error!("what is left of the relay stays");
    }
  }

  async fn while_alone(&mut self) {
    // The program ends with whoever could ask.
    let Some(Asked { ask, answer }) = self.asked.recv().await else {
      return std::future::pending().await;
    };
    let _ = answer.send(match ask {
      Ask::Connect { line, name, from } => self.comes_in(&line, &name, from).await,
      _ => Err(told!("device.not_connected")),
    });
  }

  async fn comes_in(&mut self, line: &str, name: &str, from: Source) -> Result<Reply, Told> {
    let (relay, code) = split(line).ok_or_else(|| told!("device.no_line"))?;
    match (self.is_phone(), is_for_a_phone(&code)) {
      (true, false) => return Err(told!("device.code_for_a_computer")),
      (false, true) => return Err(told!("device.code_for_a_phone")),
      _ => {}
    }
    // Before the code is used up: most who choose the wrong one only did not look.
    match (from, code::is_from_the_log(&code)) {
      (Source::Computer, true) => return Err(told!("device.from_the_log")),
      (Source::Log, false) => return Err(told!("device.from_a_computer")),
      _ => {}
    }
    let joined = joins(&relay, &code, self.is_phone()).await?;
    // The relay knows its own first code. If it could answer that one as a computer, it would be given the runner here.
    if joined.by.is_some() != (from == Source::Computer) {
      tracing::error!("not the one has answered from whom the line is said to be");
      return Err(told!("device.other_answered"));
    }
    let name = match short(name) {
      name if name.is_empty() => self.name.clone(),
      name => name,
    };
    let begun = self.kept.begin(relay, name, &joined.keys, &joined.relay_key);
    begun.map_err(not_kept)?;
    self.removed_from = None;
    if let Some(by) = joined.by {
      self.changes(|said| said.devices.push(Device::new(&by, false)))?;
    }
    (self.is_there)(true);
    Ok(Reply::Done)
  }

  /// `false` once this computer is connected to none any more.
  fn asked_while_away(&mut self, Asked { ask, answer }: Asked) -> bool {
    let reply = match ask {
      Ask::Remove(id) => self.changes(|said| said.removes(&id)),
      Ask::Rename { device, name } => self.renames(&device, &name),
      Ask::LetsUse(lets_use) => self.lets_use(lets_use),
      Ask::Disconnect => self.disconnects(),
      Ask::TakeBack | Ask::TryAgain | Ask::Follow => Ok(Reply::Done),
      Ask::Offer | Ask::Update { .. } => Err(self.why_away()),
      Ask::Connect { .. } => Err(told!("device.connected_already")),
    };
    self.shows_nobody_here();
    let _ = answer.send(reply);
    self.kept.said().is_some()
  }

  async fn connects(&mut self, said: &Said) -> Connects {
    let (keys, relay_key) = match (self.kept.own_keys(), said.relay_key()) {
      (Ok(Some(keys)), Some(relay_key)) => (keys, relay_key),
      (keys, _) => {
        tracing::error!(error = ?keys.err(), "the keys of this computer are not there");
        return Connects::NotReached;
      }
    };
    let is_phone = self.is_phone();
    let mut connecting = pin!(Line::known(&said.relay, &keys, &relay_key));
    loop {
      tokio::select! {
        line = &mut connecting => return match line {
          Ok(line) => Connects::To(Box::new(line)),
          Err(LineError::NotIn) => Connects::NotIn,
          Err(error) => {
            tracing::info!(%error, "the relay is not reached");
            Connects::NotReached
          }
        },
        Some(asked) = self.asked.recv() => if !self.asked_while_away(asked) {
          return Connects::NoMore;
        },
        (_, window) = self.doors.next() => refuse_here(is_phone, window, self.why_away()),
      }
    }
  }

  /// `false` if somebody does not want to wait.
  async fn waits(&mut self, time: Duration) -> bool {
    let end = Instant::now() + time;
    loop {
      tokio::select! {
        () = sleep_until(end) => return true,
        Some(asked) = self.asked.recv() => {
          let goes_on = asked.ask == Ask::TryAgain;
          if !self.asked_while_away(asked) || goes_on {
            return false;
          }
        }
        (_, window) = self.doors.next() => refuse_here(self.is_phone(), window, self.why_away()),
      }
    }
  }
}

fn listed(said: &Said, here: &HashSet<Id>, unknown: &[Id], updating: &HashMap<Id, Updating>) -> Vec<devices::Device> {
  let known = said.devices.iter().filter_map(|device| {
    let id = device.id()?;
    Some(devices::Device {
      id: hex(&id),
      name: device.name.clone(),
      is_here: here.contains(&id),
      is_known: true,
      is_phone: device.is_phone,
      by: said.name_of_who_brought(device),
      since: device.since,
      updating: updating.get(&id).cloned().unwrap_or_default(),
    })
  });
  let unknown = unknown.iter().map(|id| devices::Device {
    id: hex(id),
    name: String::new(),
    is_here: here.contains(id),
    is_known: false,
    is_phone: false,
    by: String::new(),
    since: 0,
    updating: Updating::AtRest,
  });
  known.chain(unknown).collect()
}

fn not_kept(error: io::Error) -> Told {
  told!("device.not_kept", why = &error)
}

pub(super) fn short(name: &str) -> String {
  let name = name.trim().chars().filter(|letter| !letter.is_control());
  name.take(LONGEST_NAME).collect()
}
