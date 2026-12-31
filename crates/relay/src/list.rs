use std::path::{Path, PathBuf};
use std::{fs, io};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use simpleharness_sealed::keys::{Keys, Public};
use simpleharness_sealed::wire::Id;

pub struct List {
  file: PathBuf,
  devices: Vec<Public>,
}

impl List {
  pub fn load(folder: &Path) -> io::Result<Self> {
    let file = folder.join("devices.json");
    let kept: Vec<String> = match fs::read(&file) {
      Ok(bytes) => serde_json::from_slice(&bytes)?,
      Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
      Err(error) => return Err(error),
    };
    let devices = kept
      .iter()
      .map(|text| {
        let bytes = STANDARD.decode(text).map_err(io::Error::other)?;
        Public::from_bytes(&bytes).map_err(io::Error::other)
      })
      .collect::<io::Result<_>>()?;
    Ok(Self { file, devices })
  }

  pub fn add(&mut self, new: &Public) -> io::Result<()> {
    if self.devices.contains(new) {
      return Ok(());
    }
    let mut devices = self.devices.clone();
    devices.push(new.clone());
    self.keep(devices)
  }

  pub fn remove(&mut self, id: &Id) -> io::Result<()> {
    let left = self.devices.iter().filter(|device| device.id() != *id);
    self.keep(left.cloned().collect())
  }

  fn keep(&mut self, devices: Vec<Public>) -> io::Result<()> {
    let texts: Vec<String> = devices
      .iter()
      .map(|device| STANDARD.encode(device.to_bytes()))
      .collect();
    replace(&self.file, &serde_json::to_vec(&texts)?)?;
    self.devices = devices;
    Ok(())
  }

  pub fn get(&self, id: &Id) -> Option<&Public> {
    self.devices.iter().find(|device| device.id() == *id)
  }

  pub fn len(&self) -> usize {
    self.devices.len()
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
