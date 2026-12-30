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
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use simpleharness_link::data_folder::{self, Filled, Home, Place, make_private};
use simpleharness_link::told;
use simpleharness_link::told::Told;

pub use self::left::{clears, settles};
use self::list::{Kind, Listed, is_log, walk, write_list};
pub use self::target::{fits, look};

const AT_ONCE: usize = 1024 * 1024;
/// What has just ended lets go of its files a moment later.
const LETS_GO: Duration = Duration::from_secs(20);
const LOOKS_AGAIN: Duration = Duration::from_millis(100);
const ROUNDS: usize = 3;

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
  let filled = Filled {
    folder: to.into(),
    made: missing_folders(to),
  };
  // Only a start after a crash or a loss of power finds it so.
  place.not_moved = Some(told!("storage.broken_off"));
  place.filled = Some(filled.clone());
  note(home, &place)?;
  let copied = asks(goes_on, Step::Noted)
    .and_then(|()| copies(from, to, goes_on))
    .and_then(|()| {
      let new = Place {
        folder: to.into(),
        is_begun: false,
        before: Some(from.into()),
        filled: Some(filled.clone()),
        not_moved: None,
      };
      note(home, &new)
    });
  match copied {
    Ok(()) => {
      goes_on(Step::Written);
      Ok(())
    }
    Err(stopped) => {
      if clears(&filled) {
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

fn copies(from: &Path, to: &Path, goes_on: &dyn Fn(Step) -> bool) -> Result<(), Stopped> {
  // Nobody can write to it any more once this works.
  wait_until_let_go(&from.join(data_folder::DATABASE))?;
  let made = make_private(to);
  made.map_err(|error| told!("storage.not_writable", folder = shown(to), why = &error))?;
  asks(goes_on, Step::Made)?;
  let mut all = walk(from)?;
  write_list(to, &all)?;
  let total = all.iter().map(|listed| listed.size).sum();
  asks(goes_on, Step::Listed { total })?;
  let mut copy = Copy {
    from,
    to,
    goes_on,
    done: 0,
  };
  for listed in &all {
    copy.one(listed)?;
  }
  for round in 0.. {
    let now = walk(from)?;
    let changed = differences(&all, &now);
    let Some(first) = changed.first() else { break };
    if round == ROUNDS {
      return Err(told!("storage.changes", file = shown(&from.join(first))).into());
    }
    // Both, so that a half copy goes whole.
    let known: HashSet<_> = now.iter().map(|listed| listed.path.clone()).collect();
    let gone: Vec<_> = all.into_iter().filter(|listed| !known.contains(&listed.path)).collect();
    write_list(to, &[&now[..], &gone[..]].concat())?;
    left::removes(to, &gone);
    let changed: HashSet<_> = changed.into_iter().collect();
    for listed in now.iter().filter(|listed| changed.contains(&listed.path)) {
      left::removes(to, std::slice::from_ref(listed));
      copy.one(listed)?;
    }
    write_list(to, &now)?;
    all = now;
  }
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

struct Copy<'a> {
  from: &'a Path,
  to: &'a Path,
  goes_on: &'a dyn Fn(Step) -> bool,
  done: u64,
}

impl Copy<'_> {
  fn one(&mut self, listed: &Listed) -> Result<(), Stopped> {
    let (from, to) = (self.from.join(&listed.path), self.to.join(&listed.path));
    // One that has gone meanwhile is found by the next look at all of them.
    let is_gone = fs::symlink_metadata(&from).is_err_and(|error| error.kind() == io::ErrorKind::NotFound);
    match listed.kind {
      _ if is_gone => Ok(()),
      Kind::Folder => match fs::create_dir(&to) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => Err(not_copied(&from, &error)),
        _ => Ok(()),
      },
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
    let mut target = File::create(to).map_err(written)?;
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
      Err(error) if system::is_in_use(&error) && begun.elapsed() < LETS_GO => sleep(LOOKS_AGAIN),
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
