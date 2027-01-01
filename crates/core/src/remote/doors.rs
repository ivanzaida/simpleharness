use std::collections::HashMap;
use std::path::PathBuf;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use simpleharness_devices::{Doors, hex, way};
use simpleharness_link::devices::door_to;
use simpleharness_link::local::Pipe;
use simpleharness_link::runner::Way;
use simpleharness_sealed::wire::Id;
use tokio::sync::mpsc;
use tokio_util::task::AbortOnDropHandle;

/// One for each other computer: at which a window here comes in says with whose runner it wants to work.
pub struct Pipes {
  folder: PathBuf,
  open: HashMap<Id, AbortOnDropHandle<()>>,
  sender: mpsc::Sender<(Id, Way)>,
  came: mpsc::Receiver<(Id, Way)>,
}

impl Pipes {
  pub fn new(folder: PathBuf) -> Self {
    let (sender, came) = mpsc::channel(4);
    Self {
      folder,
      open: HashMap::new(),
      sender,
      came,
    }
  }
}

impl Doors for Pipes {
  fn are_for(&mut self, devices: &[Id]) {
    self.open.retain(|id, _| devices.contains(id));
    for id in devices {
      if !self.open.contains_key(id) {
        let door = keeps(door_to(&self.folder, &hex(id)), *id, self.sender.clone());
        self.open.insert(*id, AbortOnDropHandle::new(tokio::spawn(door)));
      }
    }
  }

  fn next(&mut self) -> BoxFuture<'_, (Id, Way)> {
    async {
      match self.came.recv().await {
        Some(came) => came,
        None => std::future::pending().await,
      }
    }
    .boxed()
  }
}

async fn keeps(folder: PathBuf, id: Id, sender: mpsc::Sender<(Id, Way)>) {
  let mut pipe = match Pipe::claim(&folder).await {
    Ok(pipe) => pipe,
    Err(error) => {
      tracing::error!(%error, "no window can reach another computer");
      return;
    }
  };
  loop {
    let window = way(pipe.next().await);
    if sender.send((id, window)).await.is_err() {
      return;
    }
  }
}
