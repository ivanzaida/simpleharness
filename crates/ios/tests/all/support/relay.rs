use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use simpleharness_ios::reach::{Listens, Reaches};
use simpleharness_link::devices::{self, Ask, Device, Line, Reply, Stands, Updating};
use simpleharness_link::runner::Runner;
use simpleharness_link::told::Told;
use simpleharness_ui::screen::now;
use tokio::sync::Notify;

use super::computer::{Computer, lock};

pub const RELAY: &str = "relay.kim.dev";

/// In the place of the relay and of the keeper of its connection.
#[derive(Clone)]
pub struct Relay(Arc<Inner>);

struct Inner {
  computers: Vec<Computer>,
  stands: Mutex<Stands>,
  listens: Mutex<Vec<Listens>>,
  asked: Mutex<Vec<Ask>>,
  refuses: Mutex<Option<Told>>,
  /// Then an answer comes only after `lets_go`.
  holds: Mutex<Option<Arc<Notify>>>,
}

impl Relay {
  pub fn new(computers: Vec<Computer>) -> Self {
    Self(Arc::new(Inner {
      computers,
      stands: Mutex::default(),
      listens: Mutex::default(),
      asked: Mutex::default(),
      refuses: Mutex::default(),
      holds: Mutex::default(),
    }))
  }

  pub fn computer(&self, id: &str) -> Computer {
    self.0.computers.iter().find(|of| of.id() == id).unwrap().clone()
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

  pub fn holds(&self) {
    *lock(&self.0.holds) = Some(Arc::default());
  }

  pub fn lets_go(&self) {
    if let Some(holds) = lock(&self.0.holds).take() {
      holds.notify_one();
    }
  }

  pub fn connects(&self) {
    let devices = self.0.computers.iter().map(|computer| Device {
      id: computer.id().into(),
      name: computer.called().into(),
      is_here: true,
      is_known: true,
      is_phone: false,
      by: String::new(),
      since: now(),
      updating: Updating::AtRest,
    });
    let devices = devices.collect();
    self.changes(|stands| {
      *stands = Stands {
        relay: Some(devices::Relay {
          address: RELAY.into(),
          line: Line::Connected,
        }),
        devices,
        ..Stands::default()
      };
    });
  }

  pub fn is_reached(&self, line: Line) {
    self.changes(|stands| stands.relay.as_mut().unwrap().line = line);
  }

  pub fn has(&self, computer: &str, is_here: bool) {
    self.changes(|stands| {
      let mut devices = stands.devices.iter_mut();
      devices.find(|of| of.id == computer).unwrap().is_here = is_here;
    });
  }

  pub fn changes(&self, how: impl FnOnce(&mut Stands)) {
    let mut stands = lock(&self.0.stands);
    how(&mut stands);
    lock(&self.0.listens).retain(|listens| listens(&stands));
  }
}

impl Reaches for Relay {
  fn follow(&self, listens: Listens) {
    if listens(&lock(&self.0.stands)) {
      lock(&self.0.listens).push(listens);
    }
  }

  fn ask(&self, ask: Ask) -> BoxFuture<'static, Result<Reply, Told>> {
    let own = self.clone();
    Box::pin(async move {
      lock(&own.0.asked).push(ask.clone());
      let holds = lock(&own.0.holds).clone();
      if let Some(holds) = holds {
        holds.notified().await;
      }
      if let Some(why) = lock(&own.0.refuses).clone() {
        return Err(why);
      }
      match ask {
        Ask::Connect { .. } => own.connects(),
        Ask::Disconnect => own.changes(|stands| *stands = Stands::default()),
        _ => {}
      }
      Ok(Reply::Done)
    })
  }

  fn to(&self, computer: &str, _: &str) -> Arc<dyn Runner> {
    Arc::new(self.computer(computer))
  }
}
