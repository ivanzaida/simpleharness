use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use simpleharness_link::changes::Stays;
use windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION;

use super::super::Version;
use super::super::kept::{KeptFile, place_of_folder, small};
use crate::tools::log::hash;
use crate::tools::path::{Place, Workspace, holds_keys, open};
use crate::tools::replacement::open_to_replace;
use crate::tools::text::Text;
use crate::worktrees::is_place;

/// For all files together, so that many which another program holds for long do not add up.
const PATIENCE: Duration = Duration::from_millis(500);
const PAUSE: Duration = Duration::from_millis(50);

#[derive(Clone, Debug)]
pub struct Reach {
  pub project: PathBuf,
  pub trusted: Vec<PathBuf>,
  pub data: PathBuf,
}

pub(super) enum Stand {
  AsItWas,
  Stays(Stays),
  Returns { place: Place, now: Option<Text> },
}

pub(super) struct Disk {
  workspace: Option<Workspace>,
  give_up: Instant,
}

impl Disk {
  pub fn new(reach: Option<Reach>) -> Self {
    let open = |Reach { project, trusted, data }| {
      Workspace::open(&project, &trusted, Some(&data))
        .inspect_err(|error| tracing::warn!(%error, "the project cannot be opened, so its files stay as they are"))
        .ok()
    };
    Self {
      workspace: reach.and_then(open),
      give_up: Instant::now() + PATIENCE,
    }
  }

  pub fn stand(&self, at: &str, file: &KeptFile, is_kept: bool) -> Stand {
    let now = file.is.as_ref().or(file.was.as_ref());
    let Some(place) = now.and_then(|now| self.reach(at, &now.full)) else {
      return Stand::Stays(Stays::OutOfReach);
    };
    let found = self.patiently(|| look(&place, file));
    Stand::Stays(match found {
      Ok(Found::AsItWas) => return Stand::AsItWas,
      _ if file.keys || holds_keys(&place.full) => Stays::MayHoldKeys,
      Err(_) => Stays::CannotBeWritten,
      Ok(Found::Other) => Stays::ChangedSince,
      _ if file.changed_by_others_between => Stays::ChangedSince,
      _ if file.was.as_ref().is_some_and(|was| !was.is_small()) => Stays::TooLarge,
      _ if !is_kept => Stays::NotKept,
      Ok(Found::AsLeft(Some(_))) if self.patiently(|| open_to_replace(&place.full)).is_err() => Stays::CannotBeWritten,
      Ok(Found::AsLeft(text)) => return Stand::Returns { place, now: text },
    })
  }

  pub fn remove_empty(&self, folders: &BTreeSet<String>) -> RemovedFolders {
    let mut removed = RemovedFolders::default();
    // Backwards, so that what is below a folder goes before it.
    for folder in folders.iter().rev() {
      let Some(place) = self.reach(&small(folder), folder) else {
        continue;
      };
      match self.patiently(|| fs::remove_dir(&place.full)) {
        Ok(()) => removed.folders.push(place.full),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => {
          tracing::debug!(%error, folder, "a folder that was made for a file stays");
          continue;
        }
      }
      removed.places.insert(place_of_folder(folder));
    }
    removed
  }

  /// `None` also if a link has come in the way since.
  fn reach(&self, at: &str, full: &str) -> Option<Place> {
    let workspace = self.workspace.as_ref()?;
    let place = workspace.look_up(full).ok()?;
    let is_there = !place.outside && small(&place.full.to_string_lossy()) == at;
    (is_there && !is_in_a_worktree_of(workspace.root(), &place.full)).then_some(place)
  }

  fn patiently<T>(&self, mut act: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    loop {
      match act() {
        Err(error) if is_held(&error) && Instant::now() < self.give_up => thread::sleep(PAUSE),
        done => return done,
      }
    }
  }
}

/// What a helper has done in a worktree of its own is on its branch, and does not go back with the chat.
fn is_in_a_worktree_of(folder: &Path, full: &Path) -> bool {
  let between = full.ancestors().take_while(|above| *above != folder);
  between.skip(1).any(is_place)
}

#[derive(Default)]
pub(super) struct RemovedFolders {
  /// Also of those that somebody else has removed.
  pub places: BTreeSet<String>,
  pub folders: Vec<PathBuf>,
}

fn is_held(error: &io::Error) -> bool {
  error.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32)
}

enum Found {
  AsItWas,
  AsLeft(Option<Text>),
  Other,
}

fn look(place: &Place, file: &KeptFile) -> io::Result<Found> {
  let there = match place.full.symlink_metadata() {
    Err(error) if error.kind() == io::ErrorKind::NotFound => {
      return Ok(match (&file.was, &file.is) {
        (None, _) => Found::AsItWas,
        (_, None) => Found::AsLeft(None),
        _ => Found::Other,
      });
    }
    there => there?,
  };
  let is_as_long = |version: &Option<Version>| version.as_ref().is_some_and(|version| version.bytes == there.len());
  if !there.is_file() || !is_as_long(&file.was) && !is_as_long(&file.is) {
    return Ok(Found::Other);
  }
  let mut contents = Vec::new();
  open(place)?.read_to_end(&mut contents)?;
  let now = hash(&contents);
  let is = |version: &Option<Version>| version.as_ref().is_some_and(|version| version.hash == now);
  Ok(match String::from_utf8(contents) {
    _ if is(&file.was) => Found::AsItWas,
    Ok(whole) if is(&file.is) => Found::AsLeft(Some(Text { whole, hash: now })),
    _ => Found::Other,
  })
}
