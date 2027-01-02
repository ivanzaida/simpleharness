use std::collections::HashMap;
use std::io;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use simpleharness_core::keys::Keys;
use simpleharness_core::secret::Secret;

#[derive(Default)]
pub struct MemoryKeys {
  kept: Mutex<HashMap<String, Secret>>,
  is_locked: AtomicBool,
}

impl MemoryKeys {
  pub fn lock(&self, is_locked: bool) {
    self.is_locked.store(is_locked, Ordering::SeqCst);
  }

  pub fn names(&self) -> Vec<String> {
    let mut names: Vec<_> = self.kept.lock().unwrap().keys().cloned().collect();
    names.sort();
    names
  }
}

impl Keys for MemoryKeys {
  fn read(&self, name: &str) -> io::Result<Option<Secret>> {
    if self.is_locked.load(Ordering::SeqCst) {
      return Err(io::Error::other("it is locked"));
    }
    Ok(self.kept.lock().unwrap().get(name).cloned())
  }

  fn write(&self, name: &str, secret: &Secret) -> io::Result<()> {
    self.kept.lock().unwrap().insert(name.into(), secret.clone());
    Ok(())
  }

  fn remove(&self, name: &str) -> io::Result<()> {
    self.kept.lock().unwrap().remove(name);
    Ok(())
  }
}
