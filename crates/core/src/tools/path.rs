//! Windows sends the person's sign-in to a server as soon as a path on it is looked at. So whether a path is on the
//! network is told by its spelling, and a link is only followed once it is known that it does not lead there.

use std::ffi::{OsString, c_void};
use std::fs::{self, File};
use std::io;
use std::iter;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::{Arc, PoisonError, RwLock};
use std::{ptr, slice};

use simpleharness_link::approval::Special;
use simpleharness_link::project::FolderKind;
use simpleharness_link::told;
use tokio::sync::watch;
use windows_sys::Win32::Storage::FileSystem::{
  BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_TAG_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
  FILE_NAME_NORMALIZED, FileAttributeTagInfo, GetDriveTypeW, GetFileInformationByHandle, GetFileInformationByHandleEx,
  GetFinalPathNameByHandleW, QueryDosDeviceW, VOLUME_NAME_DOS,
};
use windows_sys::Win32::UI::Shell::{FOLDERID_Profile, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath};

mod special;

pub(super) use special::Together;
pub use special::holds_keys;

/// As a text it is for a model, and the end of a sentence that begins with the path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum NoPlace {
  #[error(
    "is on a network share that belongs neither to the project nor to its trusted folders, and such a share is never \
     looked at. Take a file on this computer, or ask the user to add the folder to the project's trusted folders in \
     Settings."
  )]
  OnTheNetwork,
  #[error("depends on the current folder of a drive. Give a path relative to the workspace.")]
  FromADrive,
  #[error("names a stream inside a file. Give the path of a file, without a colon.")]
  AStream,
  #[error("names a device of Windows. Give the path of a file.")]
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
  /// Nothing in it is in the workspace, even if it is in one of the other folders.
  data: Option<PathBuf>,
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
  /// The folder `data` is never a part of a workspace, whatever is around it and whoever trusts it. There is none only
  /// where no agent gets at anything.
  pub fn open(folder: &Path, trusted: &[PathBuf], data: Option<&Path>) -> io::Result<Self> {
    let workspace = Self {
      root: real(folder)?,
      trusted: Arc::default(),
      added: watch::Sender::default(),
      beside: Arc::default(),
      is_beside: false,
      data: data.map(|data| as_on_disk(data, data)),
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
      data: self.data.clone(),
    })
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
    let full = self.followed(spelled(path, &self.root)?)?;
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
    let folders = self.folders().into_iter().skip(1);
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

  /// The project first.
  fn folders(&self) -> Vec<PathBuf> {
    let trusted = self.trusted.read().unwrap_or_else(PoisonError::into_inner);
    let from_the_start = iter::once(&self.root).chain(&*trusted);
    from_the_start.chain(&*self.added.borrow()).cloned().collect()
  }

  pub(super) fn is_data(&self, full: &Path) -> bool {
    self.data.as_ref().is_some_and(|data| full.starts_with(data))
  }

  pub(super) fn data_below(&self, full: &Path) -> Option<&Path> {
    self
      .data
      .as_deref()
      .filter(|data| *data != full && data.starts_with(full))
  }

  /// A person can trust a folder first and the one around it later, and then the outer one counts for what is in both.
  pub(super) fn around(&self, full: &Path) -> Option<PathBuf> {
    if self.is_data(full) {
      return None;
    }
    if full.starts_with(&self.root) {
      return Some(self.root.clone());
    }
    let holding = self.folders().into_iter().filter(|folder| full.starts_with(folder));
    // They are all on the way to the same place, so the shortest holds the others.
    holding.min_by_key(|folder| folder.components().count())
  }

  fn holds(&self, full: &Path) -> bool {
    self.around(full).is_some()
  }

  /// Only what is there decides where a path ends once every link is followed: the rest of it cannot lead elsewhere.
  fn followed(&self, path: PathBuf) -> Result<PathBuf, NoPlace> {
    let mut path = path;
    'links: for _ in 0..=MOST_LINKS {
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
    let folders = self.folders();
    let ours = folders
      .iter()
      .find_map(|folder| Some(folder.join(below(&path, folder)?)));
    ours.ok_or(NoPlace::OnTheNetwork)
  }
}

fn real(folder: &Path) -> io::Result<PathBuf> {
  let real = folder.canonicalize()?;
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

/// It touches no disk.
fn spelled(path: &str, base: &Path) -> Result<PathBuf, NoPlace> {
  // After `\\?\` Windows takes `/` for a part of the name. Here it is the same everywhere.
  let path = path.replace('/', "\\");
  let parts = Path::new(&path);
  let begin = match parts.components().next() {
    Some(Component::Prefix(prefix)) => match prefix.kind() {
      Prefix::Disk(_) if !parts.has_root() => return Err(NoPlace::FromADrive),
      Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => drive(char::from(letter), device)?,
      Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => PathBuf::from(format!(
        r"\\?\UNC\{}\{}\",
        server.to_string_lossy(),
        share.to_string_lossy()
      )),
      _ => return Err(NoPlace::ADevice),
    },
    Some(Component::RootDir) => top(base),
    _ => return walked(base.into(), &top(base), parts),
  };
  walked(begin.clone(), &begin, parts)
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
        if name.contains(':') {
          return Err(NoPlace::AStream);
        }
        if is_device(&name) {
          return Err(NoPlace::ADevice);
        }
        // Not with `push`: that builds Windows' long form anew for each name, and so takes 10 ms for a path of a
        // thousand. One patch can have hundreds of them.
        let text = full.as_mut_os_string();
        if !text.as_encoded_bytes().ends_with(br"\") {
          text.push(r"\");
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

/// A letter can also stand for a share, or with `subst` for a folder. So a share is known as one before anybody looks,
/// and the links on the way to such a folder are seen.
fn drive(letter: char, device: impl Fn(char) -> Result<String, NoPlace>) -> Result<PathBuf, NoPlace> {
  let mut letter = letter;
  let mut below = PathBuf::new();
  // One such letter can stand for a folder behind another one. After more than there are, they go round.
  for _ in 'A'..='Z' {
    let device = device(letter)?;
    if let Some(share) = share_behind(&device) {
      return Ok(Path::new(&format!(r"\\?\UNC\{share}\")).join(below));
    }
    let Some(folder) = device.strip_prefix(SUBSTITUTED) else {
      return Ok(Path::new(&format!(r"\\?\{}:\", letter.to_ascii_uppercase())).join(below));
    };
    let (other, rest) = folder.split_once(':').ok_or(NoPlace::ADevice)?;
    let mut other = other.chars();
    letter = match (other.next(), other.next()) {
      (Some(other), None) if other.is_ascii_alphabetic() => other,
      _ => return Err(NoPlace::ADevice),
    };
    below = Path::new(rest.trim_matches('\\')).join(below);
  }
  Err(NoPlace::ADevice)
}

const SUBSTITUTED: &str = r"\??\";

/// A look into Windows' own table of names asks no disk and no server.
fn device(letter: char) -> Result<String, NoPlace> {
  /// In windows-sys it is behind a feature that nothing else here needs.
  const DRIVE_REMOTE: u32 = 4;
  let name: Vec<u16> = format!("{letter}:\0").encode_utf16().collect();
  let mut found = [0; 1024];
  // SAFETY: the name ends with a zero, and the buffer is as long as is said.
  let length = unsafe { QueryDosDeviceW(name.as_ptr(), found.as_mut_ptr(), found.len() as u32) };
  let found = String::from_utf16_lossy(&found[..length as usize]);
  let device = found.split('\0').next().unwrap_or_default();
  if share_behind(device).is_none() && !device.starts_with(SUBSTITUTED) {
    let top: Vec<u16> = format!("{letter}:\\\0").encode_utf16().collect();
    // SAFETY: the path ends with a zero.
    if unsafe { GetDriveTypeW(top.as_ptr()) } == DRIVE_REMOTE {
      // Of a kind whose share cannot be told from its name.
      return Err(NoPlace::OnTheNetwork);
    }
  }
  Ok(device.into())
}

fn share_behind(device: &str) -> Option<&str> {
  let share = match device.strip_prefix(r"\??\UNC\") {
    // Also made by `subst`.
    Some(share) => share,
    // `\Device\Mup\;LanmanRedirector\;Z:000000000001a2b3\server\share`
    None => device.rsplit_once(r"\;")?.1.split_once('\\')?.1,
  };
  Some(share.trim_end_matches('\\'))
}

/// A whole disk that appears as a folder has no other name to put in its place. A folder on one is not meant: there
/// could be another link on the way to it.
fn is_volume(target: &Path) -> bool {
  let mut parts = target.components();
  let begins = matches!(parts.next(), Some(Component::Prefix(prefix))
    if matches!(prefix.kind(), Prefix::Verbatim(name) if name.to_string_lossy().starts_with("Volume{")));
  begins && parts.all(|part| part == Component::RootDir)
}

/// Up to `there` the path goes through no link.
fn as_on_disk(there: &Path, path: &Path) -> PathBuf {
  for there in there.ancestors() {
    if let Ok(mut real) = there.canonicalize() {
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
  let file = File::open(&place.full)?;
  match final_path(&file)? == place.full {
    true => Ok(file),
    false => Err(io::Error::other(told!("file.leads_elsewhere"))),
  }
}

fn final_path(file: &File) -> io::Result<PathBuf> {
  let mut path = vec![0; 512];
  loop {
    // SAFETY: the handle is open, and the buffer is as long as is said.
    let length = unsafe {
      GetFinalPathNameByHandleW(
        file.as_raw_handle(),
        path.as_mut_ptr(),
        path.len() as u32,
        FILE_NAME_NORMALIZED | VOLUME_NAME_DOS,
      )
    } as usize;
    match length {
      0 => return Err(io::Error::last_os_error()),
      // It did not fit, and this is what it takes.
      _ if length >= path.len() => path.resize(length + 1, 0),
      _ => return Ok(OsString::from_wide(&path[..length]).into()),
    }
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

/// Not by `USERPROFILE`, which whoever starts us can set to anything.
fn home() -> Option<PathBuf> {
  // In windows-sys it is behind a feature that nothing else here needs.
  #[link(name = "ole32")]
  unsafe extern "system" {
    fn CoTaskMemFree(memory: *const c_void);
  }
  let mut path = ptr::null_mut();
  // SAFETY: `path` is null or, if all went well, a text that ends with a zero. Either way it is ours to free.
  unsafe {
    // Without a look at whether it is there: it can be on a server that is off.
    let failed = SHGetKnownFolderPath(
      &FOLDERID_Profile,
      KF_FLAG_DONT_VERIFY as u32,
      ptr::null_mut(),
      &mut path,
    );
    let home = (failed == 0 && !path.is_null()).then(|| {
      let length = (0..).take_while(|&at| *path.add(at) != 0).count();
      OsString::from_wide(slice::from_raw_parts(path, length)).into()
    });
    CoTaskMemFree(path.cast());
    home
  }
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
  let home = home.canonicalize().unwrap_or_else(|_| home.into());
  let (name, own) = (plain(folder).to_lowercase(), Identity::of(folder));
  let is_it = |above: &Path| plain(above).to_lowercase() == name || own.is_some() && Identity::of(above) == own;
  match home.ancestors().position(is_it) {
    Some(0) => FolderKind::Home,
    Some(_) => FolderKind::AroundHome,
    None => FolderKind::Ordinary,
  }
}

fn is_volume_in_a_folder(folder: &Path) -> bool {
  // With a `\\` at its end Windows would look behind it.
  let folder: PathBuf = folder.components().collect();
  fs::read_link(folder).is_ok_and(|target| is_volume(&target))
}

/// It is the same by whichever way one comes to the folder: `\\localhost\C$\Users` is another name for `C:\Users`, and
/// nothing in the two says so.
#[derive(PartialEq, Eq)]
pub(super) struct Identity {
  disk: u32,
  folder: u64,
}

impl Identity {
  /// `None` if it is not there, or on a disk that numbers nothing.
  pub(super) fn of(folder: &Path) -> Option<Self> {
    let mut open = File::options();
    // Without a right to read anything in it. The first flag is what opens a folder. With the other one nobody is led
    // to a server by what has become a link just now.
    open
      .access_mode(0)
      .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
    let folder = open.open(folder).ok()?;
    let mut found = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is open, and `found` is what the call fills.
    if unsafe { GetFileInformationByHandle(folder.as_raw_handle(), &mut found) } == 0 {
      return None;
    }
    let number = u64::from(found.nFileIndexHigh) << 32 | u64::from(found.nFileIndexLow);
    (number != 0).then_some(Self {
      disk: found.dwVolumeSerialNumber,
      folder: number,
    })
  }
}

/// Git and others go through one as through any folder, and only take a symbolic link for a link. Both are one to Rust.
pub(crate) fn is_junction(path: &Path) -> bool {
  /// In windows-sys it is behind a feature that nothing else here needs.
  const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;
  let mut open = File::options();
  open
    .access_mode(0)
    .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
  let Ok(link) = open.open(path) else { return false };
  let mut found = FILE_ATTRIBUTE_TAG_INFO::default();
  // SAFETY: the handle is open, and `found` is what the call fills and as long as is said.
  let is_told = unsafe {
    GetFileInformationByHandleEx(
      link.as_raw_handle(),
      FileAttributeTagInfo,
      (&raw mut found).cast(),
      size_of_val(&found) as u32,
    )
  } != 0;
  is_told && found.ReparseTag == IO_REPARSE_TAG_MOUNT_POINT
}

/// Without the `\\?\` in front.
pub fn plain(path: &Path) -> String {
  let path = path.to_string_lossy();
  match path.strip_prefix(r"\\?\UNC\") {
    Some(share) => format!(r"\\{share}"),
    None => path.strip_prefix(r"\\?\").unwrap_or(&path).to_owned(),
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

fn is_on_the_network(full: &Path) -> bool {
  matches!(full.components().next(), Some(Component::Prefix(prefix))
    if matches!(prefix.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..)))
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

/// Goes by what Windows makes of it as a path, which asks no disk. `nul.txt` is one for Windows 10 and a file for
/// Windows 11. `nul .txt` is refused on both, for nobody calls a file so.
pub(crate) fn is_device(name: &str) -> bool {
  let is_one = |name: &str| {
    let path = std::path::absolute(name);
    path.is_ok_and(|path| path.as_os_str().as_encoded_bytes().starts_with(br"\\.\"))
  };
  let stem = name.split('.').next().unwrap_or(name);
  is_one(name) || stem.ends_with(' ') && is_one(stem)
}

#[cfg(test)]
mod tests {
  use super::*;

  /// These shares do not exist: nobody may look for them.
  #[test]
  fn path_on_a_network_share_is_told_by_its_spelling() {
    let open = |root: &str, trusted: &[&str]| Workspace {
      root: root.into(),
      trusted: Arc::new(RwLock::new(trusted.iter().map(PathBuf::from).collect())),
      added: watch::Sender::default(),
      beside: Arc::default(),
      is_beside: false,
      data: None,
    };
    let look = |workspace: &Workspace, path: &str| {
      let spelled = spelled(path, &workspace.root)?;
      workspace.may_be_looked_at(spelled)
    };
    let workspace = open(r"\\?\UNC\server\share\app", &[r"\\?\UNC\nas\films"]);
    let file = PathBuf::from(r"\\?\UNC\server\share\app\src\a.rs");
    for own in [
      r"src\a.rs",
      r"\\Server\Share\App\src\a.rs",
      "//server/share/app/src/a.rs",
      r"\\?\UNC\SERVER\share\app\none\..\src\a.rs",
      r"\app\src\a.rs",
    ] {
      assert_eq!(look(&workspace, own).as_ref(), Ok(&file), "{own}");
    }
    let trusted = PathBuf::from(r"\\?\UNC\nas\films\1.txt");
    assert_eq!(look(&workspace, r"\\NAS\films\1.txt"), Ok(trusted));
    for other in [
      r"\\server\share\app-old\a.rs",
      r"\\server\share\a.rs",
      r"\\server\share\app\..\a.rs",
      r"..\a.rs",
      r"\\server\other\app\a.rs",
      r"\\elsewhere\share\app\a.rs",
      r"\\?\UNC\elsewhere\share\a.rs",
      r"\\nas\music\1.txt",
    ] {
      assert_eq!(look(&workspace, other), Err(NoPlace::OnTheNetwork), "{other}");
    }

    let local = open(r"\\?\C:\app", &[]);
    assert_eq!(look(&local, r"\\server\share\app\a.rs"), Err(NoPlace::OnTheNetwork));
    let refusal = local.find(r"\\server.invalid\share\app\a.rs").unwrap_err();
    assert!(refusal.contains("network share"), "{refusal}");
  }

  #[test]
  fn path_on_a_network_drive_is_told_by_what_its_letter_stands_for() {
    for (device, share) in [
      (
        r"\Device\Mup\;LanmanRedirector\;Z:000000000001a2b3\server\share",
        Some(r"server\share"),
      ),
      (
        r"\Device\LanmanRedirector\;Z:0\server\share\folder\",
        Some(r"server\share\folder"),
      ),
      (r"\Device\VBoxMiniRdr\;Z:\vboxsvr\share", Some(r"vboxsvr\share")),
      (r"\??\UNC\server\share\folder", Some(r"server\share\folder")),
      (r"\??\C:\folder", None),
      (r"\Device\HarddiskVolume3", None),
      ("", None),
    ] {
      assert_eq!(share_behind(device), share, "{device}");
    }
    assert_eq!(drive('c', device), Ok(PathBuf::from(r"\\?\C:\")));
  }

  /// `subst` would give the person a new drive for as long as the test takes, so the table of letters is one of ours.
  #[test]
  fn path_on_a_drive_that_stands_for_a_folder_goes_on_in_that_folder() {
    let device = |letter: char| {
      Ok(String::from(match letter.to_ascii_uppercase() {
        'C' => r"\Device\HarddiskVolume3",
        'S' => r"\??\C:\folder\below",
        'T' => r"\??\s:\more",
        'U' => r"\??\C:\",
        'V' => r"\??\Z:\films",
        'X' => r"\??\Y:\",
        'Y' => r"\??\X:\",
        'W' => r"\??\GLOBALROOT\Device\Mup\server\share",
        'Z' => r"\Device\Mup\;LanmanRedirector\;Z:000000000001a2b3\server\share",
        _ => "",
      }))
    };
    for (letter, folder) in [
      ('s', r"\\?\C:\folder\below"),
      ('T', r"\\?\C:\folder\below\more"),
      ('U', r"\\?\C:\"),
      ('V', r"\\?\UNC\server\share\films"),
      ('Q', r"\\?\Q:\"),
    ] {
      let found = drive(letter, device).unwrap();
      assert_eq!(found, PathBuf::from(folder), "{letter}");
      // `..` does not lead out of the drive.
      let up = walked(found.clone(), &found, Path::new(r"\a\..\..\b.txt"));
      assert_eq!(up, Ok(found.join("b.txt")), "{letter}");
    }
    for round in ['X', 'W'] {
      assert_eq!(drive(round, device), Err(NoPlace::ADevice), "{round}");
    }
  }

  #[test]
  fn path_of_a_folder_that_is_too_much_to_trust_is_known() {
    let home = std::env::home_dir().unwrap().canonicalize().unwrap();
    for folder in home.ancestors() {
      assert!(!is_no_more_than_a_folder(folder), "{}", folder.display());
    }
    assert!(!is_no_more_than_a_folder(Path::new(r"\\?\D:\")));
    assert!(is_no_more_than_a_folder(Path::new(r"\\?\D:\films")));
    assert!(is_no_more_than_a_folder(&home.join("films")));
  }

  /// An environment belongs to a whole process, so this goes on in one of its own.
  #[test]
  fn path_of_the_persons_folder_is_known_whatever_the_environment_says() {
    let Some(home) = std::env::var_os("THE_PERSONS_FOLDER") else {
      let elsewhere = tempfile::tempdir().unwrap();
      let ran = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
          "--exact",
          "tools::path::tests::path_of_the_persons_folder_is_known_whatever_the_environment_says",
        ])
        .env("THE_PERSONS_FOLDER", std::env::home_dir().unwrap())
        .env("USERPROFILE", elsewhere.path())
        .output()
        .unwrap();
      let said = String::from_utf8_lossy(&ran.stdout);
      assert!(ran.status.success() && said.contains("1 passed"), "{said}");
      return;
    };
    let kind = |folder: &Path| kind_of(&folder.canonicalize().unwrap());
    let elsewhere = std::env::home_dir().unwrap();
    assert_ne!(elsewhere, home);
    assert_eq!(kind(home.as_ref()), FolderKind::Home);
    assert_eq!(kind(&elsewhere), FolderKind::Ordinary);
  }

  fn junction(link: &Path, target: &Path) {
    let made = std::process::Command::new("cmd")
      .args(["/c", "mklink", "/J"])
      .args([link, target])
      .output();
    assert!(made.unwrap().status.success());
  }

  #[test]
  fn path_of_a_folder_says_how_much_is_in_it() {
    let place = tempfile::tempdir().unwrap();
    let top = place.path().canonicalize().unwrap();
    let (home, link) = (top.join("Users").join("me"), top.join("link"));
    for folder in [home.join("films"), top.join("Users").join("other")] {
      fs::create_dir_all(folder).unwrap();
    }
    junction(&link, &home);
    let text = home.to_str().unwrap();

    // What Windows has for it does not have to be as the disk spells it.
    for home in [text, &text.to_uppercase(), &plain(&home), link.to_str().unwrap()] {
      let kind = |folder: &Path| kind_beside(folder, Some(Path::new(home)));
      for (above, folder) in top.join("Users").join("me").ancestors().enumerate() {
        let expected = match folder.parent() {
          Some(_) if above == 0 => FolderKind::Home,
          Some(_) => FolderKind::AroundHome,
          None => FolderKind::Drive,
        };
        assert_eq!(kind(folder), expected, "{} with {home}", folder.display());
      }
      for folder in ["Users\\me\\films", "Users\\other", "Users\\me\\none", "Users\\m"] {
        assert_eq!(kind(&top.join(folder)), FolderKind::Ordinary, "{folder} with {home}");
      }
    }
    let share = Path::new(r"\\?\UNC\server.invalid\share");
    assert_eq!(kind_beside(share, Some(&home)), FolderKind::Drive);
    // Where somebody's own folder is not there today, or nobody knows of one.
    let gone = |folder: &str| kind_beside(&top.join(folder), Some(&top.join(r"Gone\me")));
    assert_eq!(
      ["gone\\me", "gone", "Users"].map(gone),
      [FolderKind::Home, FolderKind::AroundHome, FolderKind::Ordinary]
    );
    assert_eq!(kind_beside(&home.join("films"), None), FolderKind::Home);
  }

  /// Nothing in such a path tells whose folder it is.
  #[test]
  fn path_of_the_same_folder_on_a_share_is_known() {
    let place = tempfile::tempdir().unwrap();
    let home = place.path().canonicalize().unwrap().join("me");
    fs::create_dir_all(home.join("films")).unwrap();
    for server in ["localhost", "127.0.0.1"] {
      let shared = |folder: &Path| PathBuf::from(format!(r"\\{server}\{}", plain(folder).replacen(':', "$", 1)));
      let Ok(there) = shared(&home).canonicalize() else {
        eprintln!("skipped: this account may not look at the drives of this computer over the network");
        return;
      };
      assert!(
        plain(&there).starts_with(&format!(r"\\{server}\")),
        "{}",
        there.display()
      );
      let kind = |folder: &Path| kind_beside(folder, Some(&home));
      assert_eq!(kind(&there), FolderKind::Home);
      assert_eq!(kind(there.parent().unwrap()), FolderKind::AroundHome);
      assert_eq!(kind(&there.join("films")), FolderKind::Ordinary);
      assert_eq!(kind(there.ancestors().last().unwrap()), FolderKind::Drive);
    }
  }

  #[test]
  fn path_of_a_disk_that_is_a_folder_is_all_of_a_drive() {
    let place = tempfile::tempdir().unwrap();
    let folder = place.path().canonicalize().unwrap();
    let volume = std::process::Command::new("mountvol")
      .args([&plain(&folder)[..3], "/L"])
      .output();
    let volume = String::from_utf8(volume.unwrap().stdout).unwrap();
    let kind = |folder: &Path| kind_beside(folder, Some(Path::new(r"C:\Users\nobody")));
    let disk = folder.join("disk");
    junction(&disk, Path::new(volume.trim()));
    let kinds = [kind(&disk), kind(&disk.join(""))];
    // Before anything can go wrong: nobody who tidies up behind a test is to find a way to the whole disk.
    fs::remove_dir(&disk).unwrap();
    assert_eq!(kinds, [FolderKind::Drive; 2]);
    junction(&folder.join("link"), &folder);
    assert_eq!(kind(&folder.join("link")), FolderKind::Ordinary);
  }

  /// What it says of `nul.txt` depends on the version of Windows, so that is not asked here.
  #[test]
  fn path_of_a_device_is_what_windows_takes_for_one() {
    for name in [
      "NUL",
      "nul",
      "nul.",
      "nul ",
      "nul . ",
      "nul .txt",
      "Con",
      "PRN",
      "aux",
      "COM1",
      "com9",
      "COM\u{b9}",
      "lpt\u{b3}",
      "CONIN$",
      "conout$ ",
    ] {
      assert!(is_device(name), "{name}");
    }
    for name in [
      "null",
      "COM0",
      "COM10",
      "comma",
      "con artist.txt",
      "aux files",
      " nul",
      "a.nul",
      "CLOCK",
      "-",
      "",
    ] {
      assert!(!is_device(name), "{name}");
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

  #[test]
  fn path_is_shown_as_people_write_it() {
    assert_eq!(plain(Path::new(r"\\?\C:\a\b")), r"C:\a\b");
    assert_eq!(plain(Path::new(r"\\?\UNC\server\share\a")), r"\\server\share\a");
    assert_eq!(plain(Path::new(r"C:\a")), r"C:\a");
  }
}
