use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use simpleharness_link::devices::{Ask, Device, Devices, Line, Offered, Relay, Reply, Stands, Updating};
use simpleharness_link::runner::{Runner, RunnerError, Way};
use simpleharness_link::serve::{Service, Window, serve_one};
use simpleharness_link::told::Told;
use tokio::task::AbortHandle;

use super::runner::way;
use super::scene;
use super::stage::lock;

pub const RELAY: &str = "relay.kim.dev";
pub const HERE: &str = "KIM-DESKTOP";
pub const MINI: &str = "0123456789abcdef0123456789abcdef";
pub const LAPTOP: &str = "fedcba9876543210fedcba9876543210";
pub const LINE: &str = "relay.kim.dev/7hk2m9x4pqrs3tvw8yza";
pub const FOR_PHONE: &str = "relay.kim.dev/418206";

/// In the place of the program that keeps the connection to the relay.
#[derive(Clone, Default)]
pub struct Keeper(Arc<Inner>);

#[derive(Default)]
struct Inner {
  stands: Mutex<Stands>,
  windows: Mutex<Vec<Window<Devices>>>,
  serving: Mutex<Vec<AbortHandle>>,
  asked: Mutex<Vec<Ask>>,
  refuses: Mutex<Option<Told>>,
  cannot_start: Mutex<Option<Told>>,
}

pub fn device(id: &str, name: &str, is_here: bool) -> Device {
  Device {
    id: id.into(),
    name: name.into(),
    is_here,
    is_known: true,
    is_phone: false,
    by: String::new(),
    since: scene::time("2026-03-02 09:10"),
    updating: Updating::AtRest,
  }
}

pub fn connected() -> Stands {
  let laptop = Device {
    by: "Mini PC".into(),
    since: scene::time("2026-03-05 18:30"),
    ..device(LAPTOP, "Laptop", false)
  };
  Stands {
    relay: Some(Relay {
      address: RELAY.into(),
      line: Line::Connected,
    }),
    name: HERE.into(),
    lets_use: true,
    devices: vec![device(MINI, "Mini PC", true), laptop],
    removed_from: None,
  }
}

impl Keeper {
  pub fn new() -> Self {
    let own = Self::default();
    lock(&own.0.stands).name = HERE.into();
    own
  }

  pub fn change(&self, change: impl FnOnce(&mut Stands)) {
    let mut stands = lock(&self.0.stands);
    change(&mut stands);
    lock(&self.0.windows).retain(|window| window.tell(&stands).is_ok());
  }

  pub fn stands(&self) -> Stands {
    lock(&self.0.stands).clone()
  }

  pub fn asked(&self) -> Vec<Ask> {
    std::mem::take(&mut lock(&self.0.asked))
  }

  pub fn refuses(&self, why: impl Into<Option<Told>>) {
    *lock(&self.0.refuses) = why.into();
  }

  pub fn cannot_start(&self, why: impl Into<Option<Told>>) {
    *lock(&self.0.cannot_start) = why.into();
  }

  pub fn ends(&self) {
    lock(&self.0.windows).clear();
    lock(&self.0.serving).drain(..).for_each(|serving| serving.abort());
  }
}

impl Service for Keeper {
  type Talk = Devices;

  fn answer<'a>(&'a self, window: &'a Window<Devices>, ask: Ask) -> BoxFuture<'a, Result<Reply, Told>> {
    Box::pin(async move {
      if ask == Ask::Follow {
        let stands = lock(&self.0.stands);
        let _ = window.tell(&stands);
        lock(&self.0.windows).push(window.clone());
        return Ok(Reply::Done);
      }
      lock(&self.0.asked).push(ask.clone());
      if let Some(why) = lock(&self.0.refuses).clone() {
        return Err(why);
      }
      match ask {
        Ask::Offer => {
          return Ok(Reply::Offered(Offered {
            line: LINE.into(),
            for_phone: FOR_PHONE.into(),
            until: scene::now() + 600_000,
          }));
        }
        Ask::Connect { name, .. } => self.change(|stands| {
          *stands = Stands {
            name,
            devices: Vec::new(),
            ..connected()
          };
        }),
        Ask::Remove(id) => self.change(|stands| stands.devices.retain(|device| device.id != id)),
        Ask::Disconnect => self.change(|stands| {
          *stands = Stands {
            name: HERE.into(),
            ..Stands::default()
          };
        }),
        Ask::LetsUse(lets_use) => self.change(|stands| stands.lets_use = lets_use),
        Ask::Rename { device, name } => self.change(|stands| {
          let named = stands.devices.iter_mut().find(|of| of.id == device);
          named.unwrap().name = name;
        }),
        Ask::Update { .. } | Ask::Follow | Ask::TakeBack | Ask::TryAgain => {}
      }
      Ok(Reply::Done)
    })
  }

  fn works(&self) -> bool {
    false
  }
}

impl Runner for Keeper {
  fn name(&self) -> &str {
    "This PC"
  }

  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>> {
    Box::pin(async {
      if let Some(why) = lock(&self.0.cannot_start).clone() {
        let name = self.name().to_owned();
        return Err(RunnerError::NotStarted { name, why });
      }
      let (window, program) = tokio::io::duplex(1 << 16);
      let serving = tokio::spawn(serve_one(way(program), Arc::new(self.clone())));
      lock(&self.0.serving).push(serving.abort_handle());
      Ok(way(window))
    })
  }
}
