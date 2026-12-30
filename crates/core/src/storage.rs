//! Moves the folder of the data. Until the small file names the new one, the old one stays as it is, and each start clears away
//! what a move has left.

mod browsers;
mod left;
mod list;
#[cfg_attr(target_os = "macos", path = "storage/mac.rs")]
#[cfg_attr(windows, path = "storage/windows.rs")]
mod system;
mod target;

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use simpleharness_link::data_folder::{
  self, Before, Filled, Home, Mark, Place, is_empty, is_in_use, make_private, rights,
};
use simpleharness_link::told;
use simpleharness_link::told::Told;

pub use self::left::{clears, settles};
use self::list::{Kind, LIST, Listed, is_log, walk, write_list};
pub use self::target::{fits, look};

const AT_ONCE: usize = 1024 * 1024;
/// What has just ended lets go of its files a moment later.
const LETS_GO: Duration = Duration::from_secs(20);
const LOOKS_AGAIN: Duration = Duration::from_millis(100);
const ROUNDS: usize = 3;
const STAGE: &str = "moving-";

type Opens = dyn Fn() -> io::Result<()> + Send + Sync;

#[derive(Clone)]
pub struct Means {
  pub home: PathBuf,
  pub opens_the_app: Arc<Opens>,
}

impl Means {
  /// `None` where the data stay where they are.
  pub fn of_this_computer(home: PathBuf) -> Option<Self> {
    let opens_the_app = system::opens_the_app()?;
    Some(Self { home, opens_the_app })
  }
}

#[derive(Debug)]
pub enum Stopped {
  Cancelled,
  Failed(Told),
}

impl From<Told> for Stopped {
  fn from(why: Told) -> Self {
    Self::Failed(why)
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
  Waits,
  Noted,
  Made,
  Listed { total: u64 },
  Copied { done: u64 },
  Compared,
  Placed { count: usize },
  Written,
}

/// `goes_on` hears each step and says whether the person still wants it. After [`Step::Written`] nobody can take it back.
/// `projects` are the folders in which agents work.
pub fn moves(
  home: &Home,
  from: &Path,
  to: &Path,
  projects: &[PathBuf],
  goes_on: &dyn Fn(Step) -> bool,
) -> Result<(), Stopped> {
  let mut place = noted(home, from);
  if place.before.is_some() || place.filled.is_some() {
    return Err(told!("storage.left_over").into());
  }
  match fills(home, &mut place, from, to, projects, goes_on) {
    Ok(()) => {
      goes_on(Step::Written);
      Ok(())
    }
    Err(stopped) => {
      if place.filled.as_ref().is_none_or(clears) {
        place.filled = None;
      }
      place.not_moved = match &stopped {
        Stopped::Cancelled => None,
        Stopped::Failed(why) => Some(why.clone()),
      };
      // If this fails as well, the next start clears it away and says that it was broken off.
      let _ = home.write(&place);
      Err(stopped)
    }
  }
}

fn noted(home: &Home, from: &Path) -> Place {
  home.read().ok().flatten().unwrap_or_else(|| Place {
    folder: from.into(),
    is_begun: true,
    ..Place::default()
  })
}

/// Before anything was begun.
pub fn stays(home: &Home, from: &Path, why: Told) {
  let place = Place {
    not_moved: Some(why),
    ..noted(home, from)
  };
  if let Err(error) = home.write(&place) {
    tracing::warn!(%error, "the next start does not say why the data were not moved");
  }
}

/// As long as the file that this gives is open nobody can remove or replace it, so what is opened next is the one that was looked at.
pub fn holds_what_was_moved(home: &Home, folder: &Path) -> Result<Option<File>, Told> {
  let place = home.read();
  let place = place.map_err(|error| told!("storage.not_begun", folder = shown(folder), why = &error))?;
  let place = place.filter(|place| data_folder::is_same(&place.folder, folder));
  let Some((before, is_begun)) = place.and_then(|place| Some((place.before?, place.is_begun))) else {
    return Ok(None);
  };
  let another = || told!("storage.another_database", folder = shown(folder));
  let held = patiently(is_in_use, || {
    system::stays_there(OpenOptions::new().read(true)).open(folder.join(data_folder::DATABASE))
  });
  let held = held.map_err(|_| another())?;
  let is_it = match is_begun {
    true => data_folder::holds_data(folder),
    false => database_in(folder).is_ok_and(|now| now == before.database),
  };
  is_it.then_some(Some(held)).ok_or_else(another)
}

/// With its log, in which something can still stand after a crash.
pub fn database_in(folder: &Path) -> io::Result<String> {
  let mut piece = vec![0; AT_ONCE];
  let mut digest = digest_of(&folder.join(data_folder::DATABASE), &mut piece)?;
  match digest_of(&folder.join(format!("{}-wal", data_folder::DATABASE)), &mut piece) {
    Ok(log) => digest.extend(log),
    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
    Err(error) => return Err(error),
  }
  Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn fills(
  home: &Home,
  place: &mut Place,
  from: &Path,
  to: &Path,
  projects: &[PathBuf],
  goes_on: &dyn Fn(Step) -> bool,
) -> Result<(), Stopped> {
  browsers::are_gone(from, goes_on)?;
  // Once more, for the move can have waited for hours.
  fits(from, to, projects, size(from))?;
  let not_writable = |error: io::Error| told!("storage.not_writable", folder = shown(to), why = &error);
  let not_read = |error: io::Error| told!("storage.not_read", file = shown(from), why = &error);
  let mark = Mark::of(from).map_err(not_read)?;
  let is_there = to.is_dir();
  let around = to.ancestors().find(|around| around.is_dir()).unwrap_or(to);
  let mut filled = Filled {
    folder: to.into(),
    disk: Mark::of(around).map_err(not_writable)?.disk,
    mark: is_there.then(|| Mark::of(to)).transpose().map_err(not_writable)?,
    stage: stage_name()?,
    is_copied: false,
    rights: is_there.then(|| rights(to)).transpose().map_err(not_writable)?,
    made: missing_folders(to),
  };
  // Only a start after a crash or a loss of power finds it so.
  place.not_moved = Some(told!("storage.broken_off"));
  place.filled = Some(filled.clone());
  note(home, place)?;
  asks(goes_on, Step::Noted)?;

  // Nobody can write to it any more once this works.
  wait_until_let_go(&from.join(data_folder::DATABASE))?;
  target::is_itself(to)?;
  make_private(to).map_err(not_writable)?;
  target::is_itself(to)?;
  if !is_empty(to) {
    return Err(told!("storage.not_empty", folder = shown(to)).into());
  }
  filled.mark = Some(Mark::of(to).map_err(not_writable)?);
  place.filled = Some(filled.clone());
  note(home, place)?;
  let stage = to.join(&filled.stage);
  fs::create_dir(&stage).map_err(not_writable)?;
  asks(goes_on, Step::Made)?;
  let all = copies(from, &stage, to, goes_on)?;
  filled.is_copied = true;
  place.filled = Some(filled.clone());
  note(home, place)?;
  let before = Before {
    folder: from.into(),
    mark,
    database: database_in(from).map_err(not_read)?,
  };
  puts_in_place(&all, &stage, to, goes_on)?;
  fs::remove_dir(&stage).map_err(not_writable)?;
  let new = Place {
    folder: to.into(),
    is_begun: false,
    before: Some(before),
    filled: Some(filled),
    not_moved: None,
  };
  note(home, &new)
}

fn note(home: &Home, place: &Place) -> Result<(), Stopped> {
  let noted = home.write(place);
  noted.map_err(|error| told!("storage.not_noted", why = &error).into())
}

fn asks(goes_on: &dyn Fn(Step) -> bool, step: Step) -> Result<(), Stopped> {
  match goes_on(step) {
    true => Ok(()),
    false => Err(Stopped::Cancelled),
  }
}

fn missing_folders(folder: &Path) -> Vec<PathBuf> {
  let missing = folder.ancestors().take_while(|folder| !folder.exists());
  missing.map(Path::to_owned).collect()
}

/// In bytes. What cannot be looked at counts as nothing.
pub fn size(folder: &Path) -> u64 {
  walk(folder).map_or(0, |all| all.iter().map(|listed| listed.size).sum())
}

fn stage_name() -> Result<String, Told> {
  let mut random = [0; 8];
  getrandom::fill(&mut random).map_err(|_| told!("storage.fault"))?;
  Ok(format!("{STAGE}{:016x}", u64::from_le_bytes(random)))
}

/// Fails if somebody has put something with one of these names there meanwhile. The list goes first, see [`clears`].
fn puts_in_place(all: &[Listed], stage: &Path, to: &Path, goes_on: &dyn Fn(Step) -> bool) -> Result<(), Stopped> {
  let own = all.iter().map(|listed| &*listed.path);
  let own = own.filter(|path| path.components().count() == 1);
  // Who still looks through a new folder, such as a virus scanner, keeps it from being moved.
  let is_busy = |error: &io::Error| is_in_use(error) || error.kind() == io::ErrorKind::PermissionDenied;
  for (at, name) in [Path::new(LIST)].into_iter().chain(own).enumerate() {
    let there = to.join(name);
    let placed = patiently(is_busy, || system::puts(&stage.join(name), &there));
    placed.map_err(|error| match error.kind() {
      io::ErrorKind::AlreadyExists => told!("storage.not_empty", folder = shown(to)),
      _ => told!("storage.not_copied", file = shown(&there), why = &error),
    })?;
    asks(goes_on, Step::Placed { count: at + 1 })?;
  }
  Ok(())
}

fn copies(from: &Path, stage: &Path, to: &Path, goes_on: &dyn Fn(Step) -> bool) -> Result<Vec<Listed>, Stopped> {
  let mut all = walk(from)?;
  let total = all.iter().map(|listed| listed.size).sum();
  asks(goes_on, Step::Listed { total })?;
  let mut copy = Copy {
    from,
    stage,
    to,
    goes_on,
    done: 0,
  };
  all.iter().try_for_each(|listed| copy.one(listed))?;
  for round in 0.. {
    let now = walk(from)?;
    let changed = differences(&all, &now);
    let Some(first) = changed.first() else { break };
    if round == ROUNDS {
      return Err(told!("storage.changes", file = shown(&from.join(first))).into());
    }
    let changed: HashSet<_> = changed.into_iter().collect();
    let is_changed = |listed: &&Listed| changed.contains(&listed.path);
    let old: Vec<_> = all.iter().filter(is_changed).cloned().collect();
    left::removes(stage, &old);
    now.iter().filter(is_changed).try_for_each(|listed| copy.one(listed))?;
    all = now;
  }
  write_list(stage, &all)?;
  asks(goes_on, Step::Compared)?;
  Ok(all)
}

fn differences(before: &[Listed], now: &[Listed]) -> Vec<PathBuf> {
  let known: HashMap<_, _> = before.iter().map(|listed| (&listed.path, listed)).collect();
  let there: HashSet<_> = now.iter().map(|listed| &listed.path).collect();
  let is_same = |listed: &&Listed| {
    let before = known.get(&listed.path);
    // Our own log goes on until the runner ends.
    before.is_some_and(|before| before == listed || is_log(&listed.path))
  };
  let changed = now.iter().filter(|listed| !is_same(listed));
  let gone = before.iter().filter(|listed| !there.contains(&listed.path));
  changed.chain(gone).map(|listed| listed.path.clone()).collect()
}

struct Copy<'a> {
  from: &'a Path,
  stage: &'a Path,
  to: &'a Path,
  goes_on: &'a dyn Fn(Step) -> bool,
  done: u64,
}

impl Copy<'_> {
  fn one(&mut self, listed: &Listed) -> Result<(), Stopped> {
    let (from, to) = (self.from.join(&listed.path), self.stage.join(&listed.path));
    // One that has gone meanwhile is found by the next look at all of them.
    let is_gone = fs::symlink_metadata(&from).is_err_and(|error| error.kind() == io::ErrorKind::NotFound);
    match listed.kind {
      _ if is_gone => Ok(()),
      Kind::Folder => fs::create_dir(&to).map_err(|error| not_copied(&from, &error)),
      Kind::Link => {
        let made = self.link(&from, &to);
        made.map_err(|error| told!("storage.link", file = shown(&from), why = &error).into())
      }
      Kind::File => self.file(&from, &to),
    }
  }

  /// One that leads to a place within the folder leads to the same one in the new folder, and any other where it led.
  fn link(&self, from: &Path, to: &Path) -> io::Result<()> {
    let target = fs::read_link(from)?;
    let inside = below(&target, self.from).map(|inside| self.to.join(inside));
    system::links(from, &inside.unwrap_or(target), to)
  }

  fn file(&mut self, from: &Path, to: &Path) -> Result<(), Stopped> {
    let mut source = opens(from).map_err(|error| told!("storage.not_read", file = shown(from), why = &error))?;
    let found = source.metadata().map_err(|error| not_copied(from, &error))?;
    let written = |error: io::Error| not_copied(from, &error);
    let mut target = File::create_new(to).map_err(written)?;
    let mut digest = Sha256::new();
    let mut piece = vec![0; AT_ONCE];
    // An empty one can be locked all the same, and then it cannot be read.
    while found.len() > 0 {
      let read = source.read(&mut piece);
      let read = read.map_err(|error| told!("storage.not_read", file = shown(from), why = &error))?;
      if read == 0 {
        break;
      }
      digest.update(&piece[..read]);
      target.write_all(&piece[..read]).map_err(written)?;
      self.done += read as u64;
      asks(self.goes_on, Step::Copied { done: self.done })?;
    }
    if let Ok(changed) = found.modified() {
      target.set_modified(changed).map_err(written)?;
    }
    target.sync_all().map_err(written)?;
    drop(target);
    if digest_of(to, &mut piece).map_err(written)? != digest.finalize()[..] {
      return Err(told!("storage.not_the_same", file = shown(from)).into());
    }
    if found.permissions().readonly() {
      fs::set_permissions(to, found.permissions()).map_err(written)?;
    }
    Ok(())
  }
}

fn digest_of(file: &Path, piece: &mut [u8]) -> io::Result<Vec<u8>> {
  let (mut file, mut digest) = (File::open(file)?, Sha256::new());
  loop {
    match file.read(piece)? {
      0 => return Ok(digest.finalize().to_vec()),
      read => digest.update(&piece[..read]),
    }
  }
}

fn opens(file: &Path) -> io::Result<File> {
  patiently(is_in_use, || File::open(file))
}

fn wait_until_let_go(file: &Path) -> Result<(), Stopped> {
  let only_ours = patiently(is_in_use, || {
    system::only_ours(OpenOptions::new().read(true)).open(file)
  });
  match only_ours {
    Ok(_) => Ok(()),
    Err(error) => {
      tracing::warn!(%error, "the database is still in use");
      Err(told!("storage.not_let_go").into())
    }
  }
}

fn patiently<T>(is_busy: impl Fn(&io::Error) -> bool, open: impl Fn() -> io::Result<T>) -> io::Result<T> {
  let begun = Instant::now();
  loop {
    match open() {
      Err(error) if is_busy(&error) && begun.elapsed() < LETS_GO => sleep(LOOKS_AGAIN),
      opened => return opened,
    }
  }
}

fn not_copied(file: &Path, error: &io::Error) -> Stopped {
  told!("storage.not_copied", file = shown(file), why = error).into()
}

fn shown(path: &Path) -> String {
  crate::tools::path::plain(path)
}

/// Written in capitals or not, for Windows it is the same.
fn below(path: &Path, folder: &Path) -> Option<PathBuf> {
  let (path, folder) = (PathBuf::from(shown(path)), PathBuf::from(shown(folder)));
  let mut parts = path.components();
  for own in folder.components() {
    let part = parts.next()?;
    if !part.as_os_str().eq_ignore_ascii_case(own.as_os_str()) {
      return None;
    }
  }
  Some(parts.as_path().into())
}
