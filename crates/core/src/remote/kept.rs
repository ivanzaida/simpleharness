use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use std::{fs, io};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use simpleharness_link::devices::FILE;
use simpleharness_sealed::keys::{Keys as Pair, Public};
use simpleharness_sealed::wire::Id;

use crate::keys::{Keys, unique};
use crate::secret::Secret;

/// What this computer knows of its relay and of the others. Its own secret keys are only in the store of the system.
pub struct Kept {
  folder: PathBuf,
  keys: Arc<dyn Keys>,
  said: Option<Said>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Said {
  pub relay: String,
  relay_key: String,
  /// Under which name the store has the keys of this computer.
  key: String,
  pub name: String,
  pub lets_use: bool,
  pub devices: Vec<Device>,
  /// Another computer that was away meanwhile still has them in its list.
  pub gone: Vec<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Device {
  pub key: String,
  pub name: String,
  /// The id of the one that has told this computer of it, as this one saw it and never as another says it. Empty if that was a
  /// code.
  pub by: String,
  /// How that one was called last, once it is no longer in the list.
  pub by_name: String,
  /// In milliseconds since 1970.
  pub since: u64,
}

impl Kept {
  pub fn load(folder: PathBuf, keys: Arc<dyn Keys>) -> io::Result<Self> {
    let said = match fs::read(folder.join(FILE)) {
      Ok(bytes) => Some(serde_json::from_slice(&bytes)?),
      Err(error) if error.kind() == io::ErrorKind::NotFound => None,
      Err(error) => return Err(error),
    };
    Ok(Self { folder, keys, said })
  }

  pub fn said(&self) -> Option<&Said> {
    self.said.as_ref()
  }

  pub fn begin(&mut self, relay: String, name: String, own: &Pair, relay_key: &Public) -> io::Result<()> {
    let key = format!("relay-{}", unique()?);
    self
      .keys
      .write(&key, &Secret::new(STANDARD.encode(&own.to_bytes()[..])))?;
    let said = Said {
      relay,
      relay_key: STANDARD.encode(relay_key.to_bytes()),
      key,
      name,
      lets_use: true,
      devices: Vec::new(),
      gone: Vec::new(),
    };
    self.save(&said)?;
    self.said = Some(said);
    Ok(())
  }

  /// It holds from now on, also if it can't be saved: a device that was removed must not stay for a full disk.
  pub fn change(&mut self, change: impl FnOnce(&mut Said)) -> io::Result<()> {
    match &mut self.said {
      Some(said) => change(said),
      None => return Ok(()),
    }
    self.said.as_ref().map_or(Ok(()), |said| self.save(said))
  }

  /// Each on its own: if one of them stays, nobody can use it without the other.
  pub fn forget(&mut self) -> io::Result<()> {
    let Some(said) = self.said.take() else { return Ok(()) };
    let keys = self.keys.remove(&said.key);
    fs::remove_file(self.folder.join(FILE)).and(keys)
  }

  pub fn own_keys(&self) -> io::Result<Option<Pair>> {
    let Some(said) = &self.said else { return Ok(None) };
    let secret = self.keys.read(&said.key)?.ok_or(io::ErrorKind::NotFound)?;
    let bytes = STANDARD.decode(secret.reveal()).map_err(io::Error::other)?;
    Pair::from_bytes(&bytes).map(Some).map_err(io::Error::other)
  }

  fn save(&self, said: &Said) -> io::Result<()> {
    fs::create_dir_all(&self.folder)?;
    let new = self.folder.join("remote.new");
    fs::write(&new, serde_json::to_vec_pretty(said)?)?;
    fs::rename(new, self.folder.join(FILE))
  }
}

impl Said {
  pub fn relay_key(&self) -> Option<Public> {
    public(&self.relay_key)
  }

  pub fn device(&self, id: &Id) -> Option<&Device> {
    self.devices.iter().find(|device| device.id() == Some(*id))
  }

  pub fn name_of_who_brought(&self, device: &Device) -> String {
    let by = id_of(&device.by).and_then(|by| self.device(&by));
    by.map_or(&device.by_name, |by| &by.name).clone()
  }

  pub fn removes(&mut self, id: &str) {
    let name = id_of(id)
      .and_then(|id| self.device(&id))
      .map(|device| device.name.clone());
    self
      .devices
      .retain(|device| device.id().is_none_or(|own| hex(&own) != id));
    if let Some(name) = name {
      let brought = self.devices.iter_mut().filter(|device| device.by == id);
      brought.for_each(|device| device.by_name.clone_from(&name));
    }
    if !self.gone.iter().any(|gone| gone == id) {
      self.gone.push(id.to_owned());
    }
  }
}

impl Device {
  pub fn new(public: &Public) -> Self {
    Self {
      key: STANDARD.encode(public.to_bytes()),
      name: String::new(),
      by: String::new(),
      by_name: String::new(),
      since: now(),
    }
  }

  pub fn public(&self) -> Option<Public> {
    public(&self.key)
  }

  pub fn id(&self) -> Option<Id> {
    Some(self.public()?.id())
  }
}

fn public(text: &str) -> Option<Public> {
  Public::from_bytes(&STANDARD.decode(text).ok()?).ok()
}

pub fn now() -> u64 {
  let now = SystemTime::now().duration_since(UNIX_EPOCH);
  now.unwrap_or_default().as_millis() as u64
}

pub fn hex(id: &Id) -> String {
  id.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn id_of(text: &str) -> Option<Id> {
  let mut id = Id::default();
  if text.len() != 2 * id.len() || !text.is_ascii() {
    return None;
  }
  for (at, byte) in id.iter_mut().enumerate() {
    *byte = u8::from_str_radix(&text[2 * at..2 * at + 2], 16).ok()?;
  }
  Some(id)
}
