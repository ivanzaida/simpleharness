use std::sync::Arc;

use simpleharness_ui::clock::Clock;
use tokio::runtime::Handle;

use crate::kept::Kept;
use crate::reach::Reaches;
use crate::system::System;

#[derive(Clone)]
pub struct Around {
  pub reaches: Arc<dyn Reaches>,
  pub system: Arc<dyn System>,
  pub kept: Kept,
  pub clock: Clock,
  pub runtime: Handle,
}

impl Around {
  /// It ends by itself: whatever it asks is answered or given up after a while.
  pub fn spawn(&self, does: impl Future<Output = ()> + Send + 'static) {
    self.runtime.spawn(does);
  }
}
