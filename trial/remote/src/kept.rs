//! In a file, for only the practice runner is behind it. The real one belongs in Credential Manager.

use std::fs;
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use secret::keys::{Keys, Public};
use serde::{Deserialize, Serialize};

use crate::Any;

#[derive(Serialize, Deserialize)]
pub struct Kept {
  pub relay: String,
  keys: String,
  relay_key: String,
  #[serde(alias = "phones")]
  pub devices: Vec<Device>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Device {
  pub key: String,
  #[serde(default)]
  pub name: String,
  /// A phone may only look. Another computer reaches the runner itself.
  #[serde(default)]
  pub is_computer: bool,
  pub notice_key: String,
}

impl Kept {
  pub fn new(relay: &str, keys: &Keys, relay_key: &Public) -> Any<Self> {
    Ok(Self {
      relay: relay.into(),
      keys: STANDARD.encode(&keys.to_bytes()[..]),
      relay_key: STANDARD.encode(relay_key.to_bytes()),
      devices: Vec::new(),
    })
  }

  pub fn load(folder: &Path) -> Any<Self> {
    Ok(serde_json::from_slice(&fs::read(folder.join("remote.json"))?)?)
  }

  pub fn save(&self, folder: &Path) -> Any<()> {
    fs::create_dir_all(folder)?;
    let new = folder.join("remote.new");
    fs::write(&new, serde_json::to_vec_pretty(self)?)?;
    Ok(fs::rename(new, folder.join("remote.json"))?)
  }

  pub fn keys(&self) -> Any<Keys> {
    Ok(Keys::from_bytes(&STANDARD.decode(&self.keys)?)?)
  }

  pub fn relay_key(&self) -> Any<Vec<u8>> {
    Ok(STANDARD.decode(&self.relay_key)?)
  }
}

impl Device {
  pub fn public(&self) -> Any<Public> {
    Ok(Public::from_bytes(&STANDARD.decode(&self.key)?)?)
  }
}
