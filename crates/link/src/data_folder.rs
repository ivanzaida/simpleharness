#[cfg_attr(target_os = "macos", path = "data_folder/mac.rs")]
#[cfg_attr(windows, path = "data_folder/windows.rs")]
mod system;

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
pub use system::{is_on_the_network, make_private};

use crate::told;
use crate::told::Told;

pub const FILE: &str = "data-folder.json";
const NEW: &str = "data-folder.new";
pub const DATABASE: &str = "simpleharness.db";
/// Before the folder with the small file and the folder of the data.
pub const HOME: &str = "--home";
const OF_THE_APP: &str = "simpleharness";
pub const NAME: &str = "data";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
  pub folder: PathBuf,
  /// Until a runner has worked in it, `before` is as whole as this one.
  pub is_begun: bool,
  /// To be deleted once the other one is begun.
  pub before: Option<PathBuf>,
  /// If it is not `folder`, it was broken off and goes.
  pub filled: Option<Filled>,
  pub not_moved: Option<Told>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filled {
  pub folder: PathBuf,
  /// Those that were not there before, the innermost first.
  pub made: Vec<PathBuf>,
}

impl Place {
  fn at(folder: &Path, is_begun: bool) -> Self {
    Self {
      folder: folder.into(),
      is_begun,
      ..Self::default()
    }
  }

  /// `false` if there is nothing to go back to.
  pub fn goes_back(&mut self, why: Told) -> bool {
    let before = self
      .before
      .clone()
      .filter(|before| !self.is_begun && holds_data(before));
    let Some(before) = before else { return false };
    *self = Self {
      folder: before,
      is_begun: true,
      before: None,
      filled: self.filled.take(),
      not_moved: Some(why),
    };
    true
  }
}

#[derive(Debug)]
pub enum Missing {
  Folder(PathBuf),
  /// It names a folder that nobody knows now, and a guess could begin an empty one.
  File(io::Error),
}

impl Missing {
  pub fn told(&self) -> Told {
    match self {
      Self::Folder(folder) => told!("data_folder.missing", folder = folder.display().to_string()),
      Self::File(error) => told!("data_folder.unreadable", why = error),
    }
  }
}

pub fn is_missing(why: &Told) -> bool {
  why.key == "data_folder.missing"
}

/// `true` also for [`Missing::File`].
pub fn can_be_chosen(why: &Told) -> bool {
  why.key.starts_with("data_folder.")
}

pub struct Home {
  folder: PathBuf,
  /// `None` for a copy of the program that is thrown away later.
  beside: Option<PathBuf>,
}

impl Home {
  pub fn new(folder: impl Into<PathBuf>, program: Option<&Path>) -> Self {
    Self {
      folder: folder.into(),
      beside: program.map(|program| program.join(NAME)),
    }
  }

  pub fn folder(&self) -> &Path {
    &self.folder
  }

  /// It blocks, and makes the folder at the first start of all.
  pub fn find(&self) -> Result<PathBuf, Missing> {
    match self.read().map_err(Missing::File)? {
      Some(place) => self.still_there(place),
      None => Ok(self.begins()),
    }
  }

  fn still_there(&self, mut place: Place) -> Result<PathBuf, Missing> {
    if holds_data(&place.folder) {
      return Ok(place.folder);
    }
    let missing = place.folder.clone();
    if place.goes_back(told!("data_folder.new_one_missing")) {
      self.write(&place).map_err(Missing::File)?;
      return Ok(place.folder);
    }
    if !place.is_begun && place.before.is_none() && make_private(&missing).is_ok() {
      return Ok(missing);
    }
    Err(Missing::Folder(missing))
  }

  fn begins(&self) -> PathBuf {
    let place = self.first_place();
    if let Err(error) = self.write(&place) {
      // The next start decides by the same rules, and comes to the same folder.
      tracing::warn!(%error, "where the data lies is not written down");
    }
    place.folder
  }

  fn first_place(&self) -> Place {
    if holds_data(&self.folder) {
      return Place::at(&self.folder, true);
    }
    match &self.beside {
      Some(beside) if holds_data(beside) => Place::at(beside, true),
      Some(beside) if !is_on_the_network(beside) && make_private(beside).is_ok() => Place::at(beside, false),
      _ => Place::at(&self.folder, false),
    }
  }

  /// Also takes the folder around it.
  pub fn choose(&self, chosen: &Path) -> Result<PathBuf, Told> {
    let below = [chosen.to_owned(), chosen.join(NAME), chosen.join(OF_THE_APP).join(NAME)];
    let found = below.into_iter().find(|folder| holds_data(folder));
    let found = found.ok_or_else(|| told!("data_folder.no_data", folder = chosen.display().to_string()))?;
    let filled = self.read().ok().flatten().and_then(|place| place.filled);
    let place = Place {
      filled: filled.filter(|filled| !is_same(&filled.folder, &found)),
      ..Place::at(&found, true)
    };
    let written = self.write(&place);
    written.map_err(|error| told!("data_folder.not_written", why = &error))?;
    Ok(found)
  }

  pub fn read(&self) -> io::Result<Option<Place>> {
    match fs::read(self.folder.join(FILE)) {
      Ok(json) => {
        let place: Place = serde_json::from_slice(&json)?;
        // Another version or a person can have written it.
        match place.folder.is_absolute() {
          true => Ok(Some(place)),
          false => Err(io::Error::new(io::ErrorKind::InvalidData, "it names no folder")),
        }
      }
      Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
      Err(error) => Err(error),
    }
  }

  /// On the disk when this returns: after it, the folder that is named no more can be deleted on another one.
  pub fn write(&self, place: &Place) -> io::Result<()> {
    fs::create_dir_all(&self.folder)?;
    let new = self.folder.join(NEW);
    let mut file = File::create(&new)?;
    file.write_all(&serde_json::to_vec(place)?)?;
    file.sync_all()?;
    drop(file);
    system::replace(&new, &self.folder.join(FILE))
  }
}

pub fn holds_data(folder: &Path) -> bool {
  fs::metadata(folder.join(DATABASE)).is_ok_and(|file| file.is_file())
}

pub fn is_same(one: &Path, other: &Path) -> bool {
  let real = |folder: &Path| fs::canonicalize(folder).unwrap_or_else(|_| folder.into());
  one == other || real(one) == real(other)
}

/// What says where the data lies stays where it is when they move.
pub fn stays(name: &std::ffi::OsStr) -> bool {
  [FILE, NEW].iter().any(|own| name.eq_ignore_ascii_case(own))
}

/// The folder for the data in one that has something else in it.
pub fn within(folder: &Path) -> PathBuf {
  let is_of_the_app = folder
    .file_name()
    .is_some_and(|name| name.eq_ignore_ascii_case(OF_THE_APP));
  match is_of_the_app {
    true => folder.join(NAME),
    false => folder.join(OF_THE_APP).join(NAME),
  }
}
