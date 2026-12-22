//! What one side has to say while the other is slow to take it, up to a limit. Whoever puts something in never waits.

use std::sync::Arc;

use tokio::sync::{mpsc, watch};

use crate::wire::LONGEST;

/// So many bytes may wait: the longest message, and as much again beside it.
pub const MOST_WAITING: usize = 2 * LONGEST;
/// Counted for each message at least. A short one takes more memory than it is long.
const LEAST: usize = 256;

pub fn queue<T>() -> (Inlet<T>, Outlet<T>) {
  let (sender, receiver) = mpsc::unbounded_channel();
  let waiting = Arc::new(watch::Sender::new(0));
  let inlet = Inlet {
    items: sender,
    waiting: waiting.clone(),
  };
  let outlet = Outlet {
    items: receiver,
    waiting,
  };
  (inlet, outlet)
}

/// There is no room. The side that does not take anything out has to go.
pub struct Full;

pub struct Inlet<T> {
  items: mpsc::UnboundedSender<(T, usize)>,
  /// In bytes.
  waiting: Arc<watch::Sender<usize>>,
}

impl<T> Clone for Inlet<T> {
  fn clone(&self) -> Self {
    Self {
      items: self.items.clone(),
      waiting: self.waiting.clone(),
    }
  }
}

impl<T> Inlet<T> {
  /// Where nobody takes anything out any more, the item is dropped.
  pub fn put(&self, item: T, size: usize) -> Result<(), Full> {
    if self.items.is_closed() {
      return Ok(());
    }
    let size = size.max(LEAST);
    let fits = self.waiting.send_if_modified(|waiting| {
      let fits = *waiting + size <= MOST_WAITING;
      if fits {
        *waiting += size;
      }
      fits
    });
    if !fits {
      return Err(Full);
    }
    let _ = self.items.send((item, size));
    Ok(())
  }

  /// Waits until most of it was taken out.
  pub async fn room(&self) {
    let mut waiting = self.waiting.subscribe();
    let _ = waiting.wait_for(|waiting| *waiting <= MOST_WAITING / 4).await;
  }
}

pub struct Outlet<T> {
  items: mpsc::UnboundedReceiver<(T, usize)>,
  waiting: Arc<watch::Sender<usize>>,
}

impl<T> Outlet<T> {
  /// `None` once every inlet is gone and everything was taken out. It can be dropped and called again.
  pub async fn take(&mut self) -> Option<T> {
    let (item, size) = self.items.recv().await?;
    self.waiting.send_modify(|waiting| *waiting -= size);
    Some(item)
  }
}
