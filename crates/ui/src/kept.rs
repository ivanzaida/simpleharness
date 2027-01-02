use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lurq::app::ctx::Ctx;

type All = HashMap<(TypeId, Arc<str>), Box<dyn Any + Send + Sync>>;

#[derive(Clone, Debug, Default)]
pub struct Kept(Arc<Mutex<All>>);

impl PartialEq for Kept {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

impl Kept {
  /// Where nobody provides one, it goes with the component that asks.
  pub fn of(ctx: &mut Ctx) -> Self {
    ctx.use_context::<Self>().unwrap_or_default()
  }

  pub fn get<T: Clone + Send + Sync + 'static>(&self, name: &str, first: impl FnOnce() -> T) -> T {
    if let Some(kept) = self.find(name) {
      return kept;
    }
    let first = first();
    self.put(name, first.clone());
    first
  }

  pub fn put<T: Clone + Send + Sync + 'static>(&self, name: &str, now: T) {
    self.lock().insert((TypeId::of::<T>(), name.into()), Box::new(now));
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
