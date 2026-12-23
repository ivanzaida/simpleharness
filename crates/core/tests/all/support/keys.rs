use std::collections::HashMap;
use std::io;
use std::sync::Mutex;

use simpleharness_core::keys::Keys;
use simpleharness_core::secret::Secret;

#[derive(Default)]
pub struct MemoryKeys(Mutex<HashMap<String, Secret>>);

impl MemoryKeys {
  pub fn names(&self) -> Vec<String> {
    let mut names: Vec<_> = self.0.lock().unwrap().keys().cloned().collect();
    names.sort();
    names
  }
}

impl Keys for MemoryKeys {
  fn read(&self, name: &str) -> io::Result<Option<Secret>> {
    Ok(self.0.lock().unwrap().get(name).cloned())
  }

  fn write(&self, name: &str, secret: &Secret) -> io::Result<()> {
    self.0.lock().unwrap().insert(name.into(), secret.clone());
    Ok(())
  }

  fn remove(&self, name: &str) -> io::Result<()> {
    self.0.lock().unwrap().remove(name);
    Ok(())
  }
}
