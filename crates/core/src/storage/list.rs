use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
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
pub const NEW_LIST: &str = "moved.list.new";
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

fn failed(folder: &Path, error: &io::Error) -> Told {
  told!("storage.not_writable", folder = shown(folder), why = error)
}

/// Fails if somebody else has one there.
pub fn begin_list(folder: &Path) -> Result<File, Told> {
  File::create_new(folder.join(LIST)).map_err(|error| failed(folder, &error))
}

pub fn add_to_list(file: &mut File, folder: &Path, all: &[Listed]) -> Result<(), Told> {
  let mut lines = Vec::new();
  for listed in all {
    let Ok(line) = serde_json::to_vec(listed) else {
      return Err(told!("storage.name", file = shown(&folder.join(&listed.path))));
    };
    lines.extend(line);
    lines.push(b'\n');
  }
  let written = file.write_all(&lines).and_then(|()| file.sync_all());
  written.map_err(|error| failed(folder, &error))
}

/// In place of the one that is there.
pub fn write_list(folder: &Path, all: &[Listed]) -> Result<(), Told> {
  let new = folder.join(NEW_LIST);
  let mut file = File::create(&new).map_err(|error| failed(folder, &error))?;
  add_to_list(&mut file, folder, all)?;
  drop(file);
  fs::rename(new, folder.join(LIST)).map_err(|error| failed(folder, &error))
}

/// `None` if there is none, and then nothing was copied. A last line that is cut off names nothing that was made yet.
pub fn read_list(folder: &Path) -> io::Result<Option<Vec<Listed>>> {
  let file = match File::open(folder.join(LIST)) {
    Ok(file) => file,
    Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
    Err(error) => return Err(error),
  };
  let mut all = Vec::new();
  let mut file = BufReader::new(file);
  let mut line = Vec::new();
  while file.read_until(b'\n', &mut line)? > 0 && line.ends_with(b"\n") {
    all.push(serde_json::from_slice(&line)?);
    line.clear();
  }
  Ok(Some(all))
}
