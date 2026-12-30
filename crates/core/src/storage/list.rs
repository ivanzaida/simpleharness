use std::fs::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use std::{io, str};

use serde::{Deserialize, Serialize};
use simpleharness_link::data_folder::stays;
use simpleharness_link::told;
use simpleharness_link::told::Told;

use super::shown;

/// Only what stands in it is ever deleted, in the new folder or in the old one: anything else there is somebody else's.
pub const LIST: &str = "moved.list";
const LOGS: [&str; 2] = ["runner.log", "runner.old.log"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
  Folder,
  File,
  Link,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed {
  pub path: PathBuf,
  pub kind: Kind,
  #[serde(skip)]
  pub size: u64,
  #[serde(skip)]
  pub changed: Option<SystemTime>,
}

pub fn is_log(path: &Path) -> bool {
  LOGS.iter().any(|log| path == Path::new(log))
}

/// Each folder comes before what is in it. Nothing behind a link is looked at.
pub fn walk(folder: &Path) -> Result<Vec<Listed>, Told> {
  let mut all = Vec::new();
  let mut folders = vec![PathBuf::new()];
  while let Some(within) = folders.pop() {
    let failed =
      |path: &Path, error: io::Error| told!("storage.not_read", file = shown(&folder.join(path)), why = &error);
    let entries = fs::read_dir(folder.join(&within)).map_err(|error| failed(&within, error))?;
    for entry in entries {
      let entry = entry.map_err(|error| failed(&within, error))?;
      let name = entry.file_name();
      if within.as_os_str().is_empty() && (stays(&name) || name == LIST) {
        continue;
      }
      let path = within.join(&name);
      // What a folder says of its files can be older than the files.
      let found = match fs::symlink_metadata(entry.path()) {
        Ok(found) => found,
        Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
        Err(error) => return Err(failed(&path, error)),
      };
      let kind = match found.file_type() {
        kind if kind.is_symlink() => Kind::Link,
        kind if kind.is_dir() => Kind::Folder,
        _ => Kind::File,
      };
      let is_file = kind == Kind::File;
      if kind == Kind::Folder {
        folders.push(path.clone());
      }
      all.push(Listed {
        path,
        kind,
        size: if is_file { found.len() } else { 0 },
        // That of a folder changes with every file in it, and those are looked at themselves.
        changed: found.modified().ok().filter(|_| is_file),
      });
    }
  }
  Ok(all)
}

pub fn write_list(folder: &Path, all: &[Listed]) -> Result<(), Told> {
  let failed = |error: io::Error| told!("storage.not_writable", folder = shown(folder), why = &error);
  let new = folder.join(format!("{LIST}.new"));
  let mut file = BufWriter::new(File::create(&new).map_err(failed)?);
  for listed in all {
    let Ok(line) = serde_json::to_vec(listed) else {
      return Err(told!("storage.name", file = shown(&folder.join(&listed.path))));
    };
    file
      .write_all(&line)
      .and_then(|()| file.write_all(b"\n"))
      .map_err(failed)?;
  }
  let file = file.into_inner().map_err(|error| failed(error.into_error()))?;
  file.sync_all().map_err(failed)?;
  drop(file);
  fs::rename(new, folder.join(LIST)).map_err(failed)
}

/// `None` if there is none, and then nothing was copied.
pub fn read_list(folder: &Path) -> io::Result<Option<Vec<Listed>>> {
  let file = match File::open(folder.join(LIST)) {
    Ok(file) => file,
    Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
    Err(error) => return Err(error),
  };
  let mut all = Vec::new();
  for line in BufReader::new(file).split(b'\n') {
    all.push(serde_json::from_slice(&line?)?);
  }
  Ok(Some(all))
}
