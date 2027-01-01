#[cfg_attr(target_os = "macos", path = "data_folder/mac.rs")]
#[cfg_attr(windows, path = "data_folder/windows.rs")]
mod system;

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
pub use system::{is_in_use, is_on_the_network as is_a_share, keeps_rights, make_private, rights, set_rights};

use crate::told;
use crate::told::Told;

const LETS_GO: Duration = Duration::from_secs(2);
const LOOKS_AGAIN: Duration = Duration::from_millis(10);

pub const FILE: &str = "data-folder.json";
const NEW: &str = "data-folder.new";
pub const DATABASE: &str = "simpleharness.db";
pub const HOME: &str = "--home";
const OF_THE_APP: &str = "simpleharness";
pub const NAME: &str = "data";
/// The one that the browser of the window works in.
pub const BROWSER: &str = "web";
/// Has the runner only say whether it could work in the folder.
pub const CHECKS: &str = "--holds-data";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
  pub folder: PathBuf,
  /// Until a runner has worked in it, `before` is as whole as this one.
  pub is_begun: bool,
  /// To be deleted once the other one is begun.
  pub before: Option<Before>,
  /// If it is not `folder`, it was broken off and goes.
  pub filled: Option<Filled>,
  pub not_moved: Option<Told>,
}

/// Tells a folder from another one with the same path: a drive letter can go to another disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
  pub disk: u32,
  folder: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
  There,
  /// Its disk is there without it.
  Gone,
  DiskAway,
}

impl Mark {
  pub fn of(folder: &Path) -> io::Result<Self> {
    let (disk, folder) = system::numbers(folder)?;
    match folder {
      0 => Err(io::ErrorKind::Unsupported.into()),
      _ => Ok(Self { disk, folder }),
    }
  }

  pub fn find(&self, folder: &Path) -> Found {
    match Self::of(folder) {
      Ok(mark) if mark == *self => Found::There,
      Err(error) if error.kind() != io::ErrorKind::NotFound => Found::DiskAway,
      _ if is_on_disk(folder, self.disk) => Found::Gone,
      _ => Found::DiskAway,
    }
  }
}

pub fn is_on_disk(folder: &Path, disk: u32) -> bool {
  let around = folder.ancestors().find(|around| around.exists());
  around.is_some_and(|around| system::numbers(around).is_ok_and(|(own, _)| own == disk))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Before {
  pub folder: PathBuf,
  pub mark: Mark,
  /// The digest of what was copied, which the new folder has to begin with.
  #[serde(default)]
  pub database: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filled {
  pub folder: PathBuf,
  pub disk: u32,
  /// `None` until the folder is ours: then nothing in it is.
  pub mark: Option<Mark>,
  /// The name of the folder in it into which all of it is copied first. Nobody else could have thought of it.
  pub stage: String,
  /// From then on what is no longer in `stage` has been moved out of it to its place.
  pub is_copied: bool,
  /// Those that it had before, if it was there.
  pub rights: Option<String>,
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

  /// What still goes if another folder is worked in from now on. Where all was in its place, nobody can tell any more what of it is
  /// ours, so only the folder with the random name goes.
  fn left_to_clear(&mut self) -> Option<Filled> {
    let filled = self.filled.take()?;
    if !is_same(&filled.folder, &self.folder) {
      return Some(filled);
    }
    let stage_only = Filled {
      is_copied: false,
      rights: None,
      made: Vec::new(),
      ..filled
    };
    let is_there = stage_only.folder.join(&stage_only.stage).exists();
    is_there.then_some(stage_only)
  }

  /// `false` if there is nothing to go back to.
  pub fn goes_back(&mut self, why: Told) -> bool {
    let before = self.before.clone().filter(|before| {
      !self.is_begun && before.mark.find(&before.folder) == Found::There && holds_data(&before.folder)
    });
    let Some(before) = before else { return false };
    let left = self.folder.display().to_string();
    *self = Self {
      filled: self.left_to_clear(),
      folder: before.folder,
      is_begun: true,
      before: None,
      not_moved: Some(told!("storage.went_back", why = why, folder = left)),
    };
    true
  }
}

#[derive(Debug)]
pub enum Missing {
  Folder(PathBuf),
  /// The folder is there, but what lies in it is not of the app.
  Data(PathBuf),
  /// It names a folder that nobody knows now, and a guess could begin an empty one.
  File(io::Error),
}

impl Missing {
  pub fn told(&self) -> Told {
    match self {
      Self::Folder(folder) => told!("data_folder.missing", folder = folder.display().to_string()),
      Self::Data(folder) => told!("data_folder.no_data", folder = folder.display().to_string()),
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
    let filled = place.filled.as_ref().filter(|filled| filled.folder == place.folder);
    let mark = filled.and_then(|filled| filled.mark).filter(|_| !place.is_begun);
    if mark.is_none_or(|mark| mark.find(&place.folder) == Found::There) && holds_data(&place.folder) {
      return Ok(place.folder);
    }
    let missing = place.folder.clone();
    if place.goes_back(told!("data_folder.new_one_missing")) {
      self.write(&place).map_err(Missing::File)?;
      return Ok(place.folder);
    }
    let is_there = missing.is_dir();
    // What a first start has left that was cut off.
    if !place.is_begun && place.before.is_none() && (is_there || make_private(&missing).is_ok()) {
      return Ok(missing);
    }
    Err(match is_there {
      true => Missing::Data(missing),
      false => Missing::Folder(missing),
    })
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
    // Also one that is damaged, or an empty one would hide it.
    let has_a_database = |folder: &Path| fs::metadata(folder.join(DATABASE)).is_ok_and(|file| file.len() > 0);
    if has_a_database(&self.folder) {
      return Place::at(&self.folder, true);
    }
    let can_begin = |beside: &Path| {
      let is_unused = !beside.exists() || is_empty(beside);
      is_unused && !is_on_the_network(beside) && make_private(beside).is_ok()
    };
    match &self.beside {
      Some(beside) if holds_data(beside) => Place::at(beside, true),
      Some(beside) if can_begin(beside) => Place::at(beside, false),
      _ => Place::at(&self.folder, false),
    }
  }

  /// The folder has been looked into by a runner, see [`CHECKS`].
  pub fn choose(&self, found: &Path) -> Result<(), Told> {
    let filled = self.read().ok().flatten().and_then(|mut place| place.left_to_clear());
    let place = Place {
      filled: filled.filter(|filled| !is_same(&filled.folder, found)),
      ..Place::at(found, true)
    };
    let written = self.write(&place);
    written.map_err(|error| told!("data_folder.not_written", why = &error))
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
    let old = self.folder.join(FILE);
    let begun = Instant::now();
    loop {
      match system::replace(&new, &old) {
        // A window or a virus scanner that reads it at this moment keeps it from being replaced.
        Err(error) if is_busy(&error) && begun.elapsed() < LETS_GO => sleep(LOOKS_AGAIN),
        replaced => return replaced,
      }
    }
  }
}

fn is_busy(error: &io::Error) -> bool {
  is_in_use(error) || error.kind() == io::ErrorKind::PermissionDenied
}

/// The chosen one, and those that a move makes in it.
pub fn could_hold_data(chosen: &Path) -> impl Iterator<Item = PathBuf> {
  let below = [chosen.to_owned(), chosen.join(NAME), chosen.join(OF_THE_APP).join(NAME)];
  below.into_iter().filter(|folder| holds_data(folder))
}

/// Looks only at the head of the file, which another program can have made: only a runner can tell, see [`CHECKS`].
pub fn holds_data(folder: &Path) -> bool {
  const BEGINS: &[u8] = b"SQLite format 3\0";
  let file = folder.join(DATABASE);
  let mut head = [0; 64];
  match File::open(&file).and_then(|mut file| file.read_exact(&mut head)) {
    Ok(()) => {
      // The version of our tables. After a crash at the first start it can be only in the log of the database.
      let has_tables = head[60..] != [0; 4];
      let has_a_log = || fs::metadata(folder.join(format!("{DATABASE}-wal"))).is_ok_and(|log| log.len() > 0);
      head.starts_with(BEGINS) && (has_tables || has_a_log())
    }
    Err(error) => system::is_in_use(&error),
  }
}

pub fn is_empty(folder: &Path) -> bool {
  fs::read_dir(folder).is_ok_and(|mut all| all.next().is_none())
}

/// Also if only a link on the way leads there.
pub fn is_on_the_network(folder: &Path) -> bool {
  let real = || folder.ancestors().find_map(|around| fs::canonicalize(around).ok());
  system::is_on_the_network(folder) || real().is_some_and(|real| system::is_on_the_network(&real))
}

pub fn is_same(one: &Path, other: &Path) -> bool {
  let real = |folder: &Path| fs::canonicalize(folder).unwrap_or_else(|_| folder.into());
  one == other || real(one) == real(other)
}

/// What says where the data lies stays where it is when they move, and so does what belongs to the relay.
pub fn stays(name: &std::ffi::OsStr) -> bool {
  [FILE, NEW, crate::devices::FOLDER]
    .iter()
    .any(|own| name.eq_ignore_ascii_case(own))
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
