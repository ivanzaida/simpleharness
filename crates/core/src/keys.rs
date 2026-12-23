use std::io;

use crate::secret::Secret;

pub mod windows;

/// Each of these blocks for a moment.
pub trait Keys: Send + Sync + 'static {
  fn read(&self, name: &str) -> io::Result<Option<Secret>>;
  fn write(&self, name: &str, secret: &Secret) -> io::Result<()>;
  /// It is no error if there is none.
  fn remove(&self, name: &str) -> io::Result<()>;
}

pub(crate) fn unique() -> io::Result<String> {
  let mut bytes = [0; 8];
  getrandom::fill(&mut bytes).map_err(io::Error::other)?;
  Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}
