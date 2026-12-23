//! Where keys, tokens and other secrets are kept.

use std::io;

use crate::secret::Secret;

pub mod windows;

/// A place for secrets, each under a name of ours such as `account/deepseek`. They are never in a file of ours, in a log
/// or in the environment. All of this blocks for a moment.
pub trait Keys: Send + Sync + 'static {
  fn read(&self, name: &str) -> io::Result<Option<Secret>>;
  /// Puts it in place of the one that is there.
  fn write(&self, name: &str, secret: &Secret) -> io::Result<()>;
  /// It is no error if there is none.
  fn remove(&self, name: &str) -> io::Result<()>;
}

/// The end of a name that nothing else has.
pub(crate) fn unique() -> io::Result<String> {
  let mut bytes = [0; 8];
  getrandom::fill(&mut bytes).map_err(io::Error::other)?;
  Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}
