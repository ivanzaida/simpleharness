use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::fmt::{self, Debug, Formatter};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lurq::app::ctx::Ctx;

type All = HashMap<(TypeId, Arc<str>), Box<dyn Any + Send + Sync>>;

/// What is to be as it was once the component that shows it is back. Whoever holds this provides it in `create`, and with the
/// last one who holds it all of it goes.
#[derive(Clone, Default)]
pub struct Kept(Arc<Mutex<All>>);

impl PartialEq for Kept {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

impl Debug for Kept {
  fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
    formatter.debug_struct("Kept").finish_non_exhaustive()
  }
}

impl Kept {
  /// Where nobody provides one, it goes with the component that asks.
  pub fn of(ctx: &mut Ctx) -> Self {
    ctx.use_context::<Self>().unwrap_or_default()
  }

  /// Found again by its type and by its name.
  pub fn get<T: Clone + Send + Sync + 'static>(&self, name: &str, first: impl FnOnce() -> T) -> T {
    if let Some(kept) = self.find(name) {
      return kept;
    }
    let first = first();
    let key = (TypeId::of::<T>(), name.into());
    self.lock().insert(key, Box::new(first.clone()));
    first
  }

  pub fn find<T: Clone + Send + Sync + 'static>(&self, name: &str) -> Option<T> {
    let all = self.lock();
    all.get(&(TypeId::of::<T>(), name.into()))?.downcast_ref::<T>().cloned()
  }

  pub fn within(&self, name: &str) -> Self {
    self.get(name, Self::default)
  }

  fn lock(&self) -> MutexGuard<'_, All> {
    self.0.lock().unwrap_or_else(PoisonError::into_inner)
  }
}
