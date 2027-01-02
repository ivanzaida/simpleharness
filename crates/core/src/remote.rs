//! What this computer has for the connection to a relay: its keys, its doors for the windows here, and what it gives to phones.

mod at_sign_in;
mod doors;
mod phones;
pub mod program;
mod updates;

use std::io;
use std::sync::Arc;

use simpleharness_devices::Safe;
use zeroize::Zeroizing;

use crate::keys::Keys;
use crate::secret::Secret;

pub use at_sign_in::AtSignIn;
pub use doors::Pipes;
pub use phones::Phones;
pub use updates::{GivesWay, UpdatesHere};

pub struct OfSystem(pub Arc<dyn Keys>);

impl Safe for OfSystem {
  fn read(&self, name: &str) -> io::Result<Option<Zeroizing<String>>> {
    let secret = self.0.read(name)?;
    Ok(secret.map(|secret| Zeroizing::new(secret.reveal().to_owned())))
  }

  fn write(&self, name: &str, secret: &str) -> io::Result<()> {
    self.0.write(name, &Secret::new(secret))
  }

  fn remove(&self, name: &str) -> io::Result<()> {
    self.0.remove(name)
  }
}
