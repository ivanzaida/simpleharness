use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use simpleharness_link::runner::{Runner, RunnerError, Way};
use simpleharness_link::told;
use simpleharness_sealed::wire::Id;
use tokio::io::duplex;
use tokio::sync::mpsc;

use crate::{Doors, id_of, way};

/// For a keeper in the same program as the screens, as on a phone.
pub struct Within(mpsc::Receiver<(Id, Way)>);

#[derive(Clone)]
pub struct Inwards(mpsc::Sender<(Id, Way)>);

impl Within {
  pub fn new() -> (Inwards, Self) {
    let (sender, came) = mpsc::channel(4);
    (Inwards(sender), Self(came))
  }
}

impl Doors for Within {
  fn are_for(&mut self, _: &[Id]) {}

  fn next(&mut self) -> BoxFuture<'_, (Id, Way)> {
    async {
      match self.0.recv().await {
        Some(came) => came,
        None => std::future::pending().await,
      }
    }
    .boxed()
  }
}

impl Inwards {
  /// `id` as [`Device::id`](simpleharness_link::devices::Device::id).
  pub fn to(&self, id: &str, name: &str) -> impl Runner + use<> {
    There {
      id: id.to_owned(),
      name: name.to_owned(),
      inwards: self.0.clone(),
    }
  }
}

struct There {
  id: String,
  name: String,
  inwards: mpsc::Sender<(Id, Way)>,
}

impl Runner for There {
  fn name(&self) -> &str {
    &self.name
  }

  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>> {
    Box::pin(async {
      let failed = |why| RunnerError::NotStarted {
        name: self.name.clone(),
        why,
      };
      let id = id_of(&self.id).ok_or_else(|| failed(told!("device.not_there")))?;
      let (ours, theirs) = duplex(64 * 1024);
      let sent = self.inwards.send((id, way(theirs))).await;
      sent.map_err(|_| failed(told!("device.over")))?;
      Ok(way(ours))
    })
  }

  fn is_on_this_computer(&self) -> bool {
    false
  }
}
