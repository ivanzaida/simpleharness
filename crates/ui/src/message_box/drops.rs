use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lurq::app::events::{FileDragEvent, FileDropEvent};
use lurq::components::Column;
use lurq::core::Signal;

use super::{MessageBox, Press};
use crate::signals::set;

type Takes = Arc<dyn Fn(Press) + Send + Sync>;

/// A message box looks for it in its context, and only when it is made: what stands around it provides it in `create`.
#[derive(Clone)]
pub struct Drops {
  is_over: Signal<bool>,
  takes: Arc<Mutex<Option<Takes>>>,
}

impl Default for Drops {
  fn default() -> Self {
    Self {
      is_over: Signal::new(false),
      takes: Arc::default(),
    }
  }
}

impl Drops {
  pub fn on(&self, around: Column) -> Column {
    let (enters, leaves, drops) = (self.is_over.clone(), self.is_over.clone(), self.clone());
    around
      .on_file_drag_enter(move |_: FileDragEvent| set(&enters, true))
      .on_file_drag_leave(move || set(&leaves, false))
      .on_file_drop(move |event: FileDropEvent| {
        event.stop_propagation();
        // Of files that are dropped lurq does not say that they leave.
        set(&drops.is_over, false);
        let takes = drops.takes().clone();
        if let Some(takes) = takes {
          takes(Press::Files(event.paths.paths().map(PathBuf::from).collect()));
        }
      })
  }

  pub(super) fn are_over(&self, message: &MessageBox) -> bool {
    let is_locked = message.is_locked();
    *self.takes() = (!is_locked).then(|| message.on_press.clone());
    self.is_over.get() && !is_locked
  }

  fn takes(&self) -> MutexGuard<'_, Option<Takes>> {
    self.takes.lock().unwrap_or_else(PoisonError::into_inner)
  }
}
