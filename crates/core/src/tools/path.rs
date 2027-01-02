//! Windows sends the person's sign-in to a server as soon as a path on it is looked at. So whether a path is on the
//! network is told by its spelling, and a link is only followed once it is known that it does not lead there.

use std::fs::{self, File};
use std::io;
use std::iter;
use std::path::{Component, MAIN_SEPARATOR_STR, Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};

use simpleharness_link::approval::Special;
use simpleharness_link::project::FolderKind;
use simpleharness_link::told;
use tokio::sync::watch;

use crate::worktrees::is_still;

mod special;
#[cfg_attr(windows, path = "path/windows.rs")]
#[cfg_attr(target_os = "macos", path = "path/mac.rs")]
mod system;

pub(crate) use special::Together;
pub use special::holds_keys;
pub(super) use system::Identity;
pub use system::home;
#[cfg(target_os = "macos")]
pub(super) use system::open_real;
pub use system::plain;
use system::{as_the_disk_has_it, is_volume, refused, spelled};
pub(crate) use system::{
  asks_the_person, can_be_named, disk_of, drives, is_device, is_hidden, is_junction, is_on_the_network,
  is_volume_in_a_folder, own_folders,
};

/// As a text it is for a model, and the end of a sentence that begins with the path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum NoPlace {
  #[error(
    "is on a network share that belongs neither to the project nor to its trusted folders, and such a share is never \
     looked at. Take a file on this computer, or ask the user to add the folder to the project's trusted folders in \
     Settings."
  )]
  OnTheNetwork,
  #[cfg_attr(not(windows), expect(dead_code, reason = "only Windows has drives"))]
  #[error("depends on the current folder of a drive. Give a path relative to the workspace.")]
  FromADrive,
  #[error("names a stream inside a file. Give the path of a file{}.", system::WITHOUT_A_STREAM)]
  AStream,
  #[error("names a device of {}. Give the path of a file.", system::NAME)]
  ADevice,
  #[error("goes through a link that cannot be followed. Take another path.")]
  ABadLink,
  #[error(
    "leads too deep: no tool goes further down than {} levels below a drive, counted once every link is followed. Take a \
     shorter path.",
    MOST_LEVELS
  )]
  TooDeep,
}

/// Below a file Windows finds nothing, and others say that it is no folder.
pub(crate) fn is_nothing_there(error: &io::Error) -> bool {
  matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory)
}

/// What makes and what walks folders calls itself once for each level, and a thread whose stack is full ends the whole
/// runner, with every chat in it. In a debug build there is room for 4,000 levels and not for 8,000.
pub(crate) const MOST_LEVELS: usize = 1000;

/// So many links Windows follows in one path.
const MOST_LINKS: usize = 63;

/// Each folder as the disk spells it: absolute, through no link, and beginning with `\\?\`.
pub struct Workspace {
  root: PathBuf,
  /// As the settings had them the last time somebody told.
  trusted: Arc<RwLock<Vec<PathBuf>>>,
  added: watch::Sender<Vec<PathBuf>>,
  /// Of `added`, those that a helper in a folder of its own has asked for.
  beside: Arc<RwLock<Vec<PathBuf>>>,
  is_beside: bool,
  made: RwLock<Vec<MadeWorktree>>,
  /// Nothing in it is in the workspace, even if it is in one of the other folders.
  data: Option<OwnData>,
}

/// One that the agent of the chat has made with `worktree_add`. It counts as a part of the workspace, but is no folder that the
/// person trusts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MadeWorktree {
  pub top: PathBuf,
  /// The place in it of the folder that the chat works in.
  pub folder: PathBuf,
  pub mark: String,
}

/// What a move has left holds the same chats and sign-ins as the folder of the runner, until it is deleted.
#[derive(Clone, Debug)]
pub struct OwnData {
  folder: PathBuf,
  left: Arc<RwLock<Vec<PathBuf>>>,
}

impl OwnData {
  pub fn new(folder: impl Into<PathBuf>, left: Vec<PathBuf>) -> Self {
    let as_on_disk = |folder: &PathBuf| {
      let found = as_on_disk(folder, folder);
      // Of one whose disk is away only the spelling is known, and it can come back at any time.
      spelled(&found.to_string_lossy(), &found).unwrap_or(found)
    };
    Self {
      folder: folder.into(),
      left: Arc::new(RwLock::new(left.iter().map(as_on_disk).collect())),
    }
  }

  pub fn folder(&self) -> &Path {
    &self.folder
  }

  pub fn nothing_is_left(&self) {
    self.left.write().unwrap_or_else(PoisonError::into_inner).clear();
  }

  fn all(&self) -> Vec<PathBuf> {
    let left = self.left.read().unwrap_or_else(PoisonError::into_inner);
    iter::once(&self.folder).chain(&*left).cloned().collect()
  }
}

/// There need not be anything there.
#[derive(Clone, Debug)]
pub struct Place {
  /// It begins with `\\?\`, so Windows takes every name in it as it is: for no device, and without dropping a dot at
  /// the end. A link that somebody puts in its way later is followed all the same, but not by [`open`].
  pub full: PathBuf,
  pub shown: String,
  /// What is in a trusted folder is not outside.
  pub outside: bool,
}

/// When the person trusts its folder in the meantime, it is still the same place.
impl PartialEq for Place {
  fn eq(&self, other: &Self) -> bool {
    self.full == other.full
  }
}

impl Eq for Place {}

impl Place {
  /// A folder can be called like a file with keys.
  pub(super) fn holds_keys(&self) -> bool {
    holds_keys(&self.full) && !self.full.is_dir()
  }

  /// Other programs run or obey some files by themselves, so to write there is like running a command. `call` is made
  /// of all files that the call changes, this one among them. It looks at the disk.
  pub(super) fn runs(&self, call: &Together) -> Option<Special> {
    special::runs(&self.full, &self.shown, call)
  }
}

impl Workspace {
  /// Nothing of `data` is ever a part of a workspace, whatever is around it and whoever trusts it. There is none only
  /// where no agent gets at anything.
  pub fn open(folder: &Path, trusted: &[PathBuf], data: Option<&OwnData>) -> io::Result<Self> {
    let workspace = Self {
      root: real(folder)?,
      trusted: Arc::default(),
      added: watch::Sender::default(),
      beside: Arc::default(),
      is_beside: false,
      made: RwLock::default(),
      data: data.map(|data| OwnData {
        folder: as_on_disk(&data.folder, &data.folder),
        left: data.left.clone(),
      }),
    };
    workspace.set_trusted(trusted, &[]);
    Ok(workspace)
  }

  /// Whatever the person trusts from now on, they trust for both.
  pub(super) fn beside(&self, folder: &Path) -> io::Result<Self> {
    Ok(Self {
      root: real(folder)?,
      trusted: self.trusted.clone(),
      added: self.added.clone(),
      beside: self.beside.clone(),
      is_beside: true,
      made: RwLock::default(),
      data: self.data.clone(),
    })
  }

  /// One that is gone stays among them, so that nothing is put where it was. A link that lies there by now is not followed.
  pub fn set_made(&self, made: Vec<MadeWorktree>) {
    let as_spelled = |path: PathBuf| spelled(&path.to_string_lossy(), &self.root).unwrap_or(path);
    let made = made.into_iter().map(|made| MadeWorktree {
      top: as_spelled(made.top),
      folder: as_spelled(made.folder),
      mark: made.mark,
    });
    *self.made.write().unwrap_or_else(PoisonError::into_inner) = made.collect();
  }

  pub(super) fn made_around(&self, full: &Path) -> Option<MadeWorktree> {
    let made = self.made.read().unwrap_or_else(PoisonError::into_inner);
    // Of several that have had this folder one after the other the last one counts.
    made.iter().rfind(|made| full.starts_with(&made.top)).cloned()
  }

  pub(super) fn as_in_the_root(&self, full: &Path) -> Option<PathBuf> {
    let made = self.made_around(full)?;
    let below = full.strip_prefix(&made.folder).ok()?;
    Some(self.root.components().chain(below.components()).collect())
  }

  /// Of what the person has trusted since, `saved` is among the settings by now and counts only as long as it is there;
  /// the rest stays. It blocks.
  pub fn set_trusted(&self, trusted: &[PathBuf], saved: &[PathBuf]) {
    let mut trusted = all_real(trusted);
    trusted.retain(|folder| {
      let is_ours = self.is_data(folder);
      if is_ours {
        tracing::warn!(folder = %folder.display(), "a trusted folder is left out: simpleharness keeps its own data there");
      }
      !is_ours
    });
    *self.trusted.write().unwrap_or_else(PoisonError::into_inner) = trusted;
    self.added.send_if_modified(|added| {
      added.retain(|folder| !saved.contains(&plain(folder).into()));
      // Nobody has trusted anything new.
      false
    });
  }

  /// The error is for the model, and does not say whether anything is there.
  pub fn find(&self, path: &str) -> Result<Place, String> {
    let refusal = |why| format!("`{}` {why}", shortened(path));
    self.look_up(path).map_err(refusal)
  }

  pub(crate) fn look_up(&self, path: &str) -> Result<Place, NoPlace> {
    self.resolve(path, false)
  }

  /// `None` without a look at what a path or a link on its way leads to outside of the workspace.
  pub(crate) fn picture(&self, path: &str) -> Option<Place> {
    let place = self.resolve(path, true).ok()?;
    (!place.outside && !holds_keys(&place.full)).then_some(place)
  }

  fn resolve(&self, path: &str, only_inside: bool) -> Result<Place, NoPlace> {
    let full = self.followed(spelled(path, &self.root)?, only_inside)?;
    let outside = !self.holds(&full);
    let shown = match full.strip_prefix(&self.root) {
      Ok(inside) if !outside => {
        let parts: Vec<_> = inside.iter().map(|part| part.to_string_lossy()).collect();
        if parts.is_empty() { ".".into() } else { parts.join("/") }
      }
      _ => plain(&full),
    };
    Ok(Place { full, shown, outside })
  }

  /// A folder can have become a part of it since the place was found.
  pub(super) fn sees(&self, place: &Place) -> Place {
    Place {
      outside: !self.holds(&place.full),
      ..place.clone()
    }
  }

  /// Before any link is followed, and whether anything is there or not.
  pub(crate) fn is_written_as_inside(&self, path: &str) -> bool {
    spelled(path, &self.root).is_ok_and(|path| path.starts_with(&self.root))
  }

  /// The folder has to be as [`Place::full`] spells it.
  pub(super) fn trust(&self, folder: PathBuf) {
    if !self.holds(&folder) {
      if self.is_beside {
        let mut beside = self.beside.write().unwrap_or_else(PoisonError::into_inner);
        beside.push(folder.clone());
      }
      self.added.send_modify(|added| added.push(folder));
    }
  }

  pub(super) fn is_beside(&self) -> bool {
    self.is_beside
  }

  pub fn was_trusted_beside(&self, folder: &Path) -> bool {
    let beside = self.beside.read().unwrap_or_else(PoisonError::into_inner);
    beside.iter().any(|own| Path::new(&plain(own)) == folder)
  }

  /// As people write them. Whoever keeps the project's settings adds them there.
  pub fn newly_trusted(&self) -> Vec<PathBuf> {
    self.added.borrow().iter().map(|folder| plain(folder).into()).collect()
  }

  pub fn trusting(&self) -> watch::Receiver<Vec<PathBuf>> {
    self.added.subscribe()
  }

  /// Those that are there, as people write them.
  pub fn trusted(&self) -> Vec<PathBuf> {
    let folders = self.trusted_and_root().into_iter().skip(1);
    folders.map(|folder| plain(&folder).into()).collect()
  }

  pub fn trusted_in_settings(&self) -> Vec<PathBuf> {
    let trusted = self.trusted.read().unwrap_or_else(PoisonError::into_inner);
    trusted.iter().map(|folder| plain(folder).into()).collect()
  }

  pub(super) fn is_newly_trusted(&self, place: &Place) -> bool {
    let trusted = self.trusted.read().unwrap_or_else(PoisonError::into_inner);
    let mut from_the_start = iter::once(&self.root).chain(&*trusted);
    !place.outside && !from_the_start.any(|folder| place.full.starts_with(folder))
  }

  pub(crate) fn root(&self) -> &Path {
    &self.root
  }

  /// It looks at the disk, each time: by the next call something else can lie there.
  fn made_that_hold(&self, is_it: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let made = self.made.read().unwrap_or_else(PoisonError::into_inner).clone();
    let held = made.into_iter().filter(|made| is_it(&made.top));
    let still = held.filter(|made| is_still(plain(&made.top).as_ref(), &made.mark));
    still.map(|made| made.top).collect()
  }

  /// The project first.
  fn trusted_and_root(&self) -> Vec<PathBuf> {
    let trusted = self.trusted.read().unwrap_or_else(PoisonError::into_inner);
    let from_the_start = iter::once(&self.root).chain(&*trusted);
    from_the_start.chain(&*self.added.borrow()).cloned().collect()
  }

  pub(super) fn is_data(&self, full: &Path) -> bool {
    let mut all = self.data.iter().flat_map(OwnData::all);
    all.any(|data| full.starts_with(data))
  }

  pub(super) fn data_below(&self, full: &Path) -> Vec<PathBuf> {
    let all = self.data.iter().flat_map(OwnData::all);
    all.filter(|data| data != full && data.starts_with(full)).collect()
  }

  /// A person can trust a folder first and the one around it later, and then the outer one counts for what is in both.
  pub(super) fn around(&self, full: &Path) -> Option<PathBuf> {
    if self.is_data(full) {
      return None;
    }
    if full.starts_with(&self.root) {
      return Some(self.root.clone());
    }
    let holds = |folder: &Path| full.starts_with(folder);
    let trusted = self.trusted_and_root().into_iter().filter(|folder| holds(folder));
    let holding = trusted.chain(self.made_that_hold(holds));
    // They are all on the way to the same place, so the shortest holds the others.
    holding.min_by_key(|folder| folder.components().count())
  }

  fn holds(&self, full: &Path) -> bool {
    self.around(full).is_some()
  }

  /// Only what is there decides where a path ends once every link is followed: the rest of it cannot lead elsewhere.
  fn followed(&self, path: PathBuf, only_inside: bool) -> Result<PathBuf, NoPlace> {
    let mut path = path;
    'links: for _ in 0..=MOST_LINKS {
      if only_inside {
        path = self.as_our_folders_are_spelled(&path).ok_or(NoPlace::ABadLink)?;
        if !self.holds(&path) || holds_keys(&path) {
          return Err(NoPlace::ABadLink);
        }
      }
      path = self.may_be_looked_at(path)?;
      // Our own folders go through no link.
      let mut there = self.around(&path).unwrap_or_else(|| top(&path));
      let rest = path.strip_prefix(&there).unwrap_or(Path::new("")).to_owned();
      let mut rest = rest.components();
      while let Some(part) = rest.next() {
        let next = there.join(part);
        let Ok(found) = next.symlink_metadata() else { break };
        if found.file_type().is_symlink() {
          let target = fs::read_link(&next).map_err(|_| NoPlace::ABadLink)?;
          if !is_volume(&target) {
            let target = target.to_str().ok_or(NoPlace::ABadLink)?;
            path = spelled(target, &there).map_err(|_| NoPlace::ABadLink)?;
            path.extend(rest);
            if levels(&path) > MOST_LEVELS {
              return Err(NoPlace::TooDeep);
            }
            continue 'links;
          }
        }
        there = next;
      }
      let full = as_on_disk(&there, &path);
      // Nothing that is told beforehand comes this far. By then somebody has looked, so it is not the same answer.
      return match is_on_the_network(&full) && !self.holds(&full) {
        true => Err(NoPlace::ABadLink),
        false => Ok(full),
      };
    }
    Err(NoPlace::ABadLink)
  }

  /// A path on the network has to be in one of our folders, and then begins as that is spelled.
  fn may_be_looked_at(&self, path: PathBuf) -> Result<PathBuf, NoPlace> {
    if !is_on_the_network(&path) {
      return Ok(path);
    }
    self.as_our_folders_are_spelled(&path).ok_or(NoPlace::OnTheNetwork)
  }

  fn as_our_folders_are_spelled(&self, path: &Path) -> Option<PathBuf> {
    let as_spelled = |folder: &PathBuf| Some(folder.join(below(path, folder)?));
    let trusted = self.trusted_and_root();
    trusted.iter().find_map(as_spelled).or_else(|| {
      let made = self.made_that_hold(|top| below(path, top).is_some());
      made.iter().find_map(as_spelled)
    })
  }
}

fn real(folder: &Path) -> io::Result<PathBuf> {
  let real = as_the_disk_has_it(folder)?;
  match real.is_dir() {
    true => Ok(real),
    false => Err(io::ErrorKind::NotADirectory.into()),
  }
}

/// One may be on a disk that is not there today: its files ask like any others.
fn all_real(trusted: &[PathBuf]) -> Vec<PathBuf> {
  let found = trusted.iter().filter_map(|folder| {
    let found = match folder.is_absolute() {
      true => real(folder),
      false => Err(io::ErrorKind::InvalidFilename.into()),
    };
    found
      .inspect_err(|error| tracing::warn!(%error, folder = %folder.display(), "a trusted folder is left out"))
      .ok()
  });
  found.collect()
}

/// `..` ends at `top`, like Windows does it, before any link is followed.
fn walked(from: PathBuf, top: &Path, parts: &Path) -> Result<PathBuf, NoPlace> {
  let mut full = from;
  let mut deep = levels(&full);
  for part in parts.components() {
    match part {
      Component::Prefix(_) | Component::RootDir | Component::CurDir => {}
      Component::ParentDir => {
        if full != top {
          full.pop();
          deep -= 1;
        }
      }
      Component::Normal(name) => {
        let name = name.to_string_lossy();
        if let Some(why) = refused(&name) {
          return Err(why);
        }
        // Not with `push`: that builds Windows' long form anew for each name, and so takes 10 ms for a path of a
        // thousand. One patch can have hundreds of them.
        let text = full.as_mut_os_string();
        if !text.as_encoded_bytes().ends_with(MAIN_SEPARATOR_STR.as_bytes()) {
          text.push(MAIN_SEPARATOR_STR);
        }
        text.push(&*name);
        deep += 1;
        if deep > MOST_LEVELS {
          return Err(NoPlace::TooDeep);
        }
      }
    }
  }
  Ok(full)
}

/// [`NoPlace::OnTheNetwork`] also if a link on the way leads there, and then no server was asked. `leads_to` says where a link leads.
pub(crate) fn on_this_computer(
  path: &Path,
  leads_to: &dyn Fn(&Path) -> io::Result<Option<PathBuf>>,
) -> Result<PathBuf, NoPlace> {
  let spelled = |path: &Path, base: &Path| {
    let path = by_its_letter(path).ok_or(NoPlace::ABadLink)?;
    spelled(path.to_str().ok_or(NoPlace::ABadLink)?, base)
  };
  let mut path = spelled(path, path)?;
  'links: for _ in 0..=MOST_LINKS {
    if is_on_the_network(&path) {
      return Err(NoPlace::OnTheNetwork);
    }
    let mut there = top(&path);
    let rest = path.strip_prefix(&there).unwrap_or(Path::new("")).to_owned();
    let mut rest = rest.components();
    while let Some(part) = rest.next() {
      let next = there.join(part);
      match leads_to(&next) {
        Ok(None) => there = next,
        Ok(Some(target)) => {
          path = spelled(&target, &there)?;
          path.extend(rest);
          continue 'links;
        }
        // It may be a link to a server, so nothing from here on is looked at.
        Err(_) => break,
      }
    }
    return Ok(as_on_disk(&there, &path));
  }
  Err(NoPlace::ABadLink)
}

/// A link can name its disk as `\\?\Volume{..}\`, which is always one of this computer.
fn by_its_letter(path: &Path) -> Option<PathBuf> {
  let disk = top(path);
  if !is_volume(&disk) {
    return Some(path.into());
  }
  Some(as_the_disk_has_it(&disk).ok()?.join(path.strip_prefix(&disk).ok()?))
}

pub(crate) fn leads_to(path: &Path) -> io::Result<Option<PathBuf>> {
  is_link(path)?.then(|| fs::read_link(path)).transpose()
}

/// `Ok(false)` if nothing is there, too. Nothing behind a link is looked at.
pub(crate) fn is_link(path: &Path) -> io::Result<bool> {
  match fs::symlink_metadata(path) {
    Ok(found) => Ok(found.is_symlink() && !is_volume_in_a_folder(path)),
    Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
    Err(error) => Err(error),
  }
}

/// Up to `there` the path goes through no link.
fn as_on_disk(there: &Path, path: &Path) -> PathBuf {
  for there in there.ancestors() {
    if let Ok(mut real) = as_the_disk_has_it(there) {
      // All at once, for the same reason as in `walked`.
      let rest = path.strip_prefix(there).ok();
      real.extend(rest.filter(|rest| !rest.as_os_str().is_empty()));
      return real;
    }
  }
  path.into()
}

/// Fails if a folder on the way has become a link since. Every tool that reads a file does it through this.
pub fn open(place: &Place) -> io::Result<File> {
  match system::open_there(&place.full)? {
    Some(file) => Ok(file),
    None => Err(io::Error::other(told!("file.leads_elsewhere"))),
  }
}

pub(super) fn is_no_more_than_a_folder(folder: &Path) -> bool {
  kind_of(folder) == FolderKind::Ordinary
}

/// Nobody else decides how much is in a folder, and this looks at the disk. `folder` has to be as the disk spells it,
/// through no link, and need not be there.
pub(crate) fn kind_of(folder: &Path) -> FolderKind {
  kind_beside(folder, home().as_deref())
}

fn kind_beside(folder: &Path, home: Option<&Path>) -> FolderKind {
  if folder.parent().is_none() || is_volume_in_a_folder(folder) {
    // Also if it is the one with the person's folder in it.
    return FolderKind::Drive;
  }
  // Nobody can tell then, and to ask once too often does no harm.
  let Some(home) = home else {
    return FolderKind::Home;
  };
  // It can be on a server that is off. Then its name has to do.
  let home = as_the_disk_has_it(home).unwrap_or_else(|_| home.into());
  let (name, own) = (plain(folder).to_lowercase(), Identity::of(folder));
  let is_it = |above: &Path| plain(above).to_lowercase() == name || own.is_some() && Identity::of(above) == own;
  match home.ancestors().position(is_it) {
    Some(0) => FolderKind::Home,
    Some(_) => FolderKind::AroundHome,
    None => FolderKind::Ordinary,
  }
}

/// A conversation carries what a refusal repeats from then on, and a model can make up a path that is megabytes long.
/// Both ends of it are left, for the last name tells which file it is.
pub(crate) fn shortened(name: &str) -> String {
  /// In bytes, and more than most paths on Windows have.
  const LONGEST: usize = 300;
  if name.len() <= LONGEST {
    return name.into();
  }
  let (begin, end) = (name.floor_char_boundary(100), name.ceil_char_boundary(name.len() - 150));
  format!("{}...{}", &name[..begin], &name[end..])
}

pub(super) fn levels(full: &Path) -> usize {
  let names = full.components().filter(|part| matches!(part, Component::Normal(_)));
  names.count()
}

fn top(path: &Path) -> PathBuf {
  path.ancestors().last().unwrap_or(path).into()
}

/// `None` for `base` itself, which has to be absolute. No disk is asked.
pub(crate) fn seen_from(base: &Path, path: &str) -> Option<String> {
  let spell = |path: &str| spelled(path, base);
  let Ok(base) = spell(&base.to_string_lossy()) else {
    return Some(path.into());
  };
  let Ok(full) = spelled(path, &base) else {
    return Some(path.into());
  };
  let Some(inside) = below(&full, &base) else {
    return Some(plain(&full));
  };
  let parts: Vec<_> = inside.iter().map(|part| part.to_string_lossy()).collect();
  (!parts.is_empty()).then(|| parts.join("/"))
}

/// Whatever the case of the letters. The disk may tell them apart, but it is not asked here.
fn below(path: &Path, folder: &Path) -> Option<PathBuf> {
  let lower = |part: Component| part.as_os_str().to_string_lossy().to_lowercase();
  let mut parts = path.components();
  for own in folder.components() {
    if lower(parts.next()?) != lower(own) {
      return None;
    }
  }
  Some(parts.collect())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn path_is_told_from_the_folder_that_it_is_in() {
    let base = if cfg!(windows) {
      r"C:\Projects\app"
    } else {
      "/projects/app"
    };
    let beside = if cfg!(windows) {
      r"C:\Projects\other"
    } else {
      "/projects/other"
    };
    let whole = format!("{base}/packages/a");
    for (path, seen) in [
      (".", None),
      ("packages/..", None),
      (base, None),
      ("./packages/a/", Some("packages/a")),
      (&whole, Some("packages/a")),
      ("../other", Some(beside)),
      (beside, Some(beside)),
    ] {
      assert_eq!(seen_from(Path::new(base), path).as_deref(), seen, "{path}");
    }
  }

  #[test]
  fn path_that_is_long_is_repeated_with_both_ends() {
    for whole in ["", "src/a.rs", &"a".repeat(300)] {
      assert_eq!(shortened(whole), whole);
    }
    // Cut between two characters, also where each takes four bytes.
    for letter in ["a", "\u{df}", "\u{1f6a2}"] {
      let short = shortened(&format!("{}/last.rs", letter.repeat(500_000)));
      assert!(
        short.len() <= 253 && short.starts_with(letter) && short.ends_with("/last.rs"),
        "{short}"
      );
      assert_eq!(shortened(&short), short);
    }
  }
}
