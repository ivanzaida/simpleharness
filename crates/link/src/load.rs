//! How much one side has said that the other has not taken yet. It keeps the memory in bounds when one of them is slow.

use std::sync::Arc;

use tokio::sync::watch;

use crate::wire::{HEAD, LONGEST};

/// Two of the longest messages, in bytes.
pub const MOST: usize = 2 * (LONGEST + HEAD);
/// With no more than this ahead of it, every message fits.
pub const HALF: usize = MOST / 2;
/// Counted for each message at least. A short one takes more memory than it is long.
const LEAST: usize = 256;

/// What a message counts, by its length as it is sent. Both sides count alike.
pub fn weight(size: usize) -> usize {
  size.max(LEAST)
}

/// The sum of what waits, for all that add to it.
#[derive(Clone, Default)]
pub struct Load(Arc<watch::Sender<usize>>);

impl Load {
  /// Adds a message now, or says that it would be too much.
  pub fn add(&self, weight: usize) -> bool {
    self.add_if(weight, |load| load + weight <= MOST)
  }

  /// Waits until no more than `ahead` is waiting, and then adds the message in the same step: everybody who waits here
  /// wakes at the same time, and only one of them may find the room that has become free.
  pub async fn add_after(&self, weight: usize, ahead: usize) {
    while !self.add_if(weight, |load| load <= ahead) {
      self.at_most(ahead).await;
    }
  }

  /// Something was taken.
  pub fn take(&self, weight: usize) {
    self.0.send_modify(|load| *load = load.saturating_sub(weight));
  }

  /// Waits until no more than this is waiting.
  pub async fn at_most(&self, most: usize) {
    // It cannot fail: the sender is here.
    let _ = self.0.subscribe().wait_for(|load| *load <= most).await;
  }

  /// Waits until at least this is there, and takes all of it.
  pub async fn take_all_from(&self, least: usize) -> usize {
    let _ = self.0.subscribe().wait_for(|load| *load >= least).await;
    self.0.send_replace(0)
  }

  /// Adds without a limit. For what is counted and not held.
  pub fn count(&self, weight: usize) {
    self.0.send_modify(|load| *load += weight);
  }

  fn add_if(&self, weight: usize, fits: impl FnOnce(usize) -> bool) -> bool {
    self.0.send_if_modified(|load| {
      let fits = fits(*load);
      if fits {
        *load += weight;
      }
      fits
    })
  }
}
