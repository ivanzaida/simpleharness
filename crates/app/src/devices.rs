use std::ffi::OsString;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use lurq::core::Signal;
use simpleharness_link::devices::{self as link, Ask, Reply, Stands, Updating};
use simpleharness_link::messages::Refusal;
use simpleharness_link::runner::{Runner, RunnerError};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::window::Link;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::signals::{set, until};
use tokio::runtime::Handle;
use tokio_util::task::AbortOnDropHandle;

use crate::known::connection::refusal;

const AGAIN: Duration = Duration::from_secs(3);
const PATIENCE: Duration = Duration::from_secs(1);
const COMPUTER: &str = "--computer";

/// The relay and the other devices of the person, as the program tells them that keeps the connection. It runs only for as
/// long as somebody looks, or as this computer is there for the others.
#[derive(Clone)]
pub struct Devices(Arc<Inner>);

struct Inner {
  keeper: Arc<dyn Runner>,
  clock: Clock,
  stands: Signal<Option<Arc<Stands>>>,
  trouble: Signal<Option<Told>>,
  link: Mutex<Option<(u64, Link<link::Devices>)>>,
  last: AtomicU64,
}

#[must_use = "it follows only as long as this is kept"]
pub struct Following {
  devices: Devices,
  number: u64,
  _follows: AbortOnDropHandle<()>,
}

impl Drop for Following {
  fn drop(&mut self) {
    self.devices.lets_go(self.number);
  }
}

impl Devices {
  pub fn new(keeper: Arc<dyn Runner>, clock: Clock) -> Self {
    Self(Arc::new(Inner {
      keeper,
      clock,
      stands: Signal::new(None),
      trouble: Signal::new(None),
      link: Mutex::default(),
      last: AtomicU64::new(0),
    }))
  }

  /// `None` until it was told once.
  pub fn stands(&self) -> &Signal<Option<Arc<Stands>>> {
    &self.0.stands
  }

  pub fn trouble(&self) -> &Signal<Option<Told>> {
    &self.0.trouble
  }

  pub fn follow(&self, runtime: &Handle) -> Following {
    let number = self.0.last.fetch_add(1, Ordering::Relaxed) + 1;
    let own = self.clone();
    let follows = runtime.spawn(async move {
      loop {
        let why = own.listens(number).await;
        own.lets_go(number);
        set(&own.0.trouble, Some(why));
        own.0.clock.after(AGAIN).await;
      }
    });
    Following {
      devices: self.clone(),
      number,
      _follows: AbortOnDropHandle::new(follows),
    }
  }

  /// What it has changed does not come with the answer, and until it is there the old would be shown again.
  pub async fn ask(&self, ask: Ask) -> Result<Reply, Refusal> {
    let link = self.link().as_ref().map(|(_, link)| link.clone());
    let link = link.ok_or_else(|| refusal(told!("device.over")))?;
    let reply = match link.ask(ask.clone()).await {
      Ok(reply) => reply.map_err(refusal)?,
      Err(error) => return Err(refusal(why(&error))),
    };
    let is_shown = move |stands: &Option<Arc<Stands>>| stands.as_ref().is_some_and(|stands| is_done(&ask, stands));
    tokio::select! {
      () = until(&self.0.stands, is_shown) => {}
      () = self.0.clock.after(PATIENCE) => {}
    }
    Ok(reply)
  }

  async fn listens(&self, number: u64) -> Told {
    let (link, mut heard) = match Link::<link::Devices>::open(&*self.0.keeper).await {
      Ok(open) => open,
      Err(error) => return why(&error),
    };
    *self.link() = Some((number, link.clone()));
    if let Err(error) = link.ask(Ask::Follow).await {
      return why(&error);
    }
    drop(link);
    loop {
      match heard.next().await {
        Ok(stands) => {
          set(&self.0.stands, Some(Arc::new(stands)));
          set(&self.0.trouble, None);
        }
        Err(error) => return why(&error),
      }
    }
  }

  fn lets_go(&self, number: u64) {
    self.link().take_if(|(own, _)| *own == number);
  }

  fn link(&self) -> MutexGuard<'_, Option<(u64, Link<link::Devices>)>> {
    self.0.link.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

fn why(error: &RunnerError) -> Told {
  match error {
    RunnerError::NotStarted { why, .. } | RunnerError::Lost { why, .. } => told!("device.keeper_gone", why),
    other => other.told().whole(),
  }
}

fn is_done(ask: &Ask, stands: &Stands) -> bool {
  match ask {
    Ask::Connect { .. } => stands.relay.is_some(),
    Ask::Disconnect => stands.relay.is_none(),
    Ask::Remove(id) => stands.devices.iter().all(|device| device.id != *id),
    Ask::LetsUse(lets_use) => stands.lets_use == *lets_use,
    Ask::Rename { device, name } => {
      let mut renamed = stands.devices.iter().filter(|there| there.id == *device);
      renamed.all(|there| there.name == *name)
    }
    Ask::Update { device, by_itself, .. } => {
      let mut asked = stands.devices.iter().filter(|there| there.id == *device);
      asked.all(|there| match there.updating {
        Updating::AtRest => false,
        Updating::Waits => *by_itself,
        Updating::Goes | Updating::Failed { .. } => true,
      })
    }
    Ask::Follow | Ask::Offer | Ask::TakeBack | Ask::TryAgain => true,
  }
}

/// The computer that a window works with, if it is not this one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Another {
  pub id: String,
  pub name: String,
}

impl Another {
  /// Anybody can start this program with whatever they like, and the id becomes a part of a path.
  pub fn told(arguments: impl IntoIterator<Item = OsString>) -> Option<Self> {
    let arguments: Vec<OsString> = arguments.into_iter().take(4).collect();
    let [first, id, name] = &*arguments else { return None };
    let id = id.to_str().filter(|_| first == COMPUTER)?;
    let is_an_id = id.len() == 32 && id.bytes().all(|sign| sign.is_ascii_hexdigit());
    is_an_id.then(|| Self {
      id: id.to_ascii_lowercase(),
      name: name.to_string_lossy().into_owned(),
    })
  }

  pub fn arguments(&self) -> [&str; 3] {
    [COMPUTER, &self.id, &self.name]
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  const ID: &str = "0123456789abcdef0123456789abcdef";

  fn told(arguments: &[&str]) -> Option<Another> {
    Another::told(arguments.iter().map(OsString::from))
  }

  #[test]
  fn devices_take_another_computer_only_by_a_whole_id() {
    let another = Another {
      id: ID.into(),
      name: "Mini PC".into(),
    };
    assert_eq!(told(&another.arguments()), Some(another));
    for wrong in [
      &[][..],
      &["simpleharness://chat/7"],
      &[COMPUTER, ID],
      &[COMPUTER, ID, "Mini PC", "more"],
      &["--other", ID, "Mini PC"],
      &[COMPUTER, "..", "Mini PC"],
      &[COMPUTER, r"..\..\..\..\Windows\System32\drive", "Mini PC"],
    ] {
      assert_eq!(told(wrong), None, "{wrong:?}");
    }
  }
}
