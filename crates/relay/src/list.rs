use std::path::{Path, PathBuf};
use std::{fs, io};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use simpleharness_sealed::keys::{Keys, Public};
use simpleharness_sealed::wire::Id;

const MOST: usize = 50;
const MOST_GONE: usize = 10_000;

pub struct List {
  file: PathBuf,
  devices: Vec<Public>,
  /// None of them gets in again, whoever lets it in: one that was removed can have left a helper behind.
  gone: Vec<Id>,
  is_saved: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct Kept {
  devices: Vec<String>,
  gone: Vec<String>,
}

impl List {
  pub fn load(folder: &Path) -> io::Result<Self> {
    let file = folder.join("list.json");
    let kept: Kept = match fs::read(&file) {
      Ok(bytes) => serde_json::from_slice(&bytes)?,
      Err(error) if error.kind() == io::ErrorKind::NotFound => Kept::default(),
      Err(error) => return Err(error),
    };
    let bytes = |text: &String| STANDARD.decode(text).map_err(io::Error::other);
    let device = |text| Public::from_bytes(&bytes(text)?).map_err(io::Error::other);
    let id = |text| Id::try_from(bytes(text)?).map_err(|_| io::Error::from(io::ErrorKind::InvalidData));
    Ok(Self {
      file,
      devices: kept.devices.iter().map(device).collect::<io::Result<_>>()?,
      gone: kept.gone.iter().map(id).collect::<io::Result<_>>()?,
      is_saved: true,
    })
  }

  pub fn add(&mut self, new: &Public) -> io::Result<()> {
    if self.devices.contains(new) {
      return Ok(());
    }
    if self.gone.contains(&new.id()) || self.devices.len() >= MOST || self.gone.len() >= MOST_GONE {
      return Err(io::ErrorKind::PermissionDenied.into());
    }
    self.devices.push(new.clone());
    let saved = self.save();
    if saved.is_err() {
      self.devices.pop();
    }
    saved
  }

  /// Holds from now on, also if it can't be saved.
  pub fn remove(&mut self, id: &Id) -> io::Result<()> {
    if self.get(id).is_some() {
      self.devices.retain(|device| device.id() != *id);
      self.gone.push(*id);
      self.is_saved = false;
    }
    match self.is_saved {
      true => Ok(()),
      false => self.save(),
    }
  }

  fn save(&mut self) -> io::Result<()> {
    let devices = self.devices.iter().map(|device| STANDARD.encode(device.to_bytes()));
    let kept = Kept {
      devices: devices.collect(),
      gone: self.gone.iter().map(|id| STANDARD.encode(id)).collect(),
    };
    replace(&self.file, &serde_json::to_vec(&kept)?)?;
    self.is_saved = true;
    Ok(())
  }

  pub fn get(&self, id: &Id) -> Option<&Public> {
    self.devices.iter().find(|device| device.id() == *id)
  }

  pub fn len(&self) -> usize {
    self.devices.len()
  }

  pub fn ids(&self) -> impl Iterator<Item = Id> {
    self.devices.iter().map(Public::id)
  }

  pub fn is_empty(&self) -> bool {
    self.devices.is_empty()
  }
}

pub fn own_keys(folder: &Path) -> io::Result<Keys> {
  let file = folder.join("keys");
  match fs::read(&file) {
    Ok(bytes) => Keys::from_bytes(&bytes).map_err(io::Error::other),
    Err(error) if error.kind() == io::ErrorKind::NotFound => {
      let keys = Keys::new().map_err(io::Error::other)?;
      replace(&file, &keys.to_bytes())?;
      Ok(keys)
    }
    Err(error) => Err(error),
  }
}

fn replace(file: &Path, bytes: &[u8]) -> io::Result<()> {
  let new = file.with_extension("new");
  let mut options = fs::OpenOptions::new();
  options.write(true).create(true).truncate(true);
  #[cfg(unix)]
  std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
  let mut opened = options.open(&new)?;
  io::Write::write_all(&mut opened, bytes)?;
  opened.sync_all()?;
  drop(opened);
  fs::rename(new, file)
}
