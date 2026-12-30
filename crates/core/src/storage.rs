//! Moves the folder of the data. Until the small file names the new one, the old one stays as it is, and each start clears away
//! what a move has left.

mod left;
mod list;
#[cfg_attr(target_os = "macos", path = "storage/mac.rs")]
#[cfg_attr(windows, path = "storage/windows.rs")]
mod system;
mod target;

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::mem;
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

use self::left::undoes;
pub use self::left::{clears, settles};
use self::list::{Kind, Listed, add_to_list, begin_list, is_log, walk, write_list};
pub use self::target::{fits, look};

const AT_ONCE: usize = 1024 * 1024;
/// What has just ended lets go of its files a moment later.
const LETS_GO: Duration = Duration::from_secs(20);
const LOOKS_AGAIN: Duration = Duration::from_millis(100);
const ROUNDS: usize = 3;
/// Each time the disk has to write down where the list is by now.
const NOTED_AT_ONCE: usize = 64;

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
  Noted,
  Made,
  Listed { total: u64 },
  Copied { done: u64 },
  Compared,
  Written,
}

/// `goes_on` hears each step and says whether the person still wants it. After [`Step::Written`] nobody can take it back.
pub fn moves(home: &Home, from: &Path, to: &Path, goes_on: &dyn Fn(Step) -> bool) -> Result<(), Stopped> {
  let mut place = home.read().ok().flatten().unwrap_or_else(|| Place {
    folder: from.into(),
    is_begun: true,
    ..Place::default()
  });
  if place.before.is_some() || place.filled.is_some() {
    return Err(told!("storage.left_over").into());
  }
  let mut copied = Copied::default();
  match fills(home, &mut place, from, to, &mut copied, goes_on) {
    Ok(()) => {
      goes_on(Step::Written);
      Ok(())
    }
    Err(stopped) => {
      if place.filled.as_ref().is_none_or(|filled| undoes(filled, &copied)) {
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

fn fills(
  home: &Home,
  place: &mut Place,
  from: &Path,
  to: &Path,
  copied: &mut Copied,
  goes_on: &dyn Fn(Step) -> bool,
) -> Result<(), Stopped> {
  // Once more, for the move can have waited for hours.
  fits(from, to, size(from))?;
  let not_writable = |error: io::Error| told!("storage.not_writable", folder = shown(to), why = &error);
  let before = Before {
    folder: from.into(),
    mark: Mark::of(from).map_err(|error| told!("storage.not_read", file = shown(from), why = &error))?,
  };
  let is_there = to.is_dir();
  let around = to.ancestors().find(|around| around.is_dir()).unwrap_or(to);
  let mut filled = Filled {
    folder: to.into(),
    disk: Mark::of(around).map_err(not_writable)?.disk,
    mark: is_there.then(|| Mark::of(to)).transpose().map_err(not_writable)?,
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
  make_private(to).map_err(not_writable)?;
  target::is_itself(to)?;
  if !is_empty(to) {
    return Err(told!("storage.not_empty", folder = shown(to)).into());
  }
  filled.mark = Some(Mark::of(to).map_err(not_writable)?);
  place.filled = Some(filled.clone());
  note(home, place)?;
  copied.begins(to)?;
  asks(goes_on, Step::Made)?;
  copies(from, to, copied, goes_on)?;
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

fn copies(from: &Path, to: &Path, copied: &mut Copied, goes_on: &dyn Fn(Step) -> bool) -> Result<(), Stopped> {
  let mut all = walk(from)?;
  let total = all.iter().map(|listed| listed.size).sum();
  asks(goes_on, Step::Listed { total })?;
  let mut copy = Copy {
    from,
    to,
    goes_on,
    done: 0,
    copied,
  };
  copy.all(&all)?;
  for round in 0.. {
    let now = walk(from)?;
    let changed = differences(&all, &now);
    let Some(first) = changed.first() else { break };
    if round == ROUNDS {
      return Err(told!("storage.changes", file = shown(&from.join(first))).into());
    }
    let changed: HashSet<_> = changed.into_iter().collect();
    copy.copied.takes_back(to, &changed);
    let again: Vec<_> = now
      .iter()
      .filter(|listed| changed.contains(&listed.path))
      .cloned()
      .collect();
    copy.all(&again)?;
    all = now;
  }
  write_list(to, &all)?;
  asks(goes_on, Step::Compared)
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

/// What this move has made in the new folder. Nothing else there is ever deleted.
#[derive(Default)]
struct Copied {
  list: Option<File>,
  all: Vec<Listed>,
}

impl Copied {
  fn begins(&mut self, to: &Path) -> Result<(), Told> {
    self.list = Some(begin_list(to)?);
    Ok(())
  }

  /// On the disk before any of them is made, so that after a loss of power it is known which are half copied.
  fn notes(&mut self, to: &Path, next: &[Listed]) -> Result<(), Stopped> {
    let is_there = |listed: &Listed| fs::symlink_metadata(to.join(&listed.path)).is_ok();
    if next.iter().any(is_there) {
      return Err(told!("storage.not_empty", folder = shown(to)).into());
    }
    let list = self.list.as_mut().ok_or_else(|| told!("storage.fault"))?;
    Ok(add_to_list(list, to, next)?)
  }

  fn takes_back(&mut self, to: &Path, changed: &HashSet<PathBuf>) {
    let (old, kept) = mem::take(&mut self.all)
      .into_iter()
      .partition(|listed| changed.contains(&listed.path));
    self.all = kept;
    left::removes(to, &old);
  }
}

struct Copy<'a> {
  from: &'a Path,
  to: &'a Path,
  goes_on: &'a dyn Fn(Step) -> bool,
  done: u64,
  copied: &'a mut Copied,
}

impl Copy<'_> {
  fn all(&mut self, all: &[Listed]) -> Result<(), Stopped> {
    for next in all.chunks(NOTED_AT_ONCE) {
      self.copied.notes(self.to, next)?;
      next.iter().try_for_each(|listed| self.one(listed))?;
    }
    Ok(())
  }

  fn one(&mut self, listed: &Listed) -> Result<(), Stopped> {
    let (from, to) = (self.from.join(&listed.path), self.to.join(&listed.path));
    // One that has gone meanwhile is found by the next look at all of them.
    let is_gone = fs::symlink_metadata(&from).is_err_and(|error| error.kind() == io::ErrorKind::NotFound);
    match listed.kind {
      _ if is_gone => Ok(()),
      Kind::Folder => {
        fs::create_dir(&to).map_err(|error| not_copied(&from, &error))?;
        self.copied.all.push(listed.clone());
        Ok(())
      }
      Kind::Link => {
        let made = self.link(&from, &to);
        made.map_err(|error| told!("storage.link", file = shown(&from), why = &error))?;
        self.copied.all.push(listed.clone());
        Ok(())
      }
      Kind::File => self.file(listed, &from, &to),
    }
  }

  /// One that leads to a place within the folder leads to the same one in the new folder, and any other where it led.
  fn link(&self, from: &Path, to: &Path) -> io::Result<()> {
    let target = fs::read_link(from)?;
    let inside = below(&target, self.from).map(|inside| self.to.join(inside));
    system::links(from, &inside.unwrap_or(target), to)
  }

  fn file(&mut self, listed: &Listed, from: &Path, to: &Path) -> Result<(), Stopped> {
    let mut source = opens(from).map_err(|error| told!("storage.not_read", file = shown(from), why = &error))?;
    let found = source.metadata().map_err(|error| not_copied(from, &error))?;
    let written = |error: io::Error| not_copied(from, &error);
    let mut target = File::create_new(to).map_err(written)?;
    self.copied.all.push(listed.clone());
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
  patiently(|| File::open(file))
}

fn wait_until_let_go(file: &Path) -> Result<(), Stopped> {
  let only_ours = patiently(|| system::only_ours(OpenOptions::new().read(true)).open(file));
  match only_ours {
    Ok(_) => Ok(()),
    Err(error) => {
      tracing::warn!(%error, "the database is still in use");
      Err(told!("storage.not_let_go").into())
    }
  }
}

fn patiently<T>(open: impl Fn() -> io::Result<T>) -> io::Result<T> {
  let begun = Instant::now();
  loop {
    match open() {
      Err(error) if is_in_use(&error) && begun.elapsed() < LETS_GO => sleep(LOOKS_AGAIN),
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
