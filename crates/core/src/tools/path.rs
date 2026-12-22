//! Where a path really leads, and whether that is inside the workspace.
//!
//! Windows sends the person's sign-in to a server as soon as a path on it is looked at. So whether a path is on the
//! network is told by its spelling, and a link is only followed once it is known that it does not lead there.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io;
use std::iter;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::{PoisonError, RwLock};

use windows_sys::Win32::Storage::FileSystem::{
  FILE_NAME_NORMALIZED, GetDriveTypeW, GetFinalPathNameByHandleW, QueryDosDeviceW, VOLUME_NAME_DOS,
};

/// Why a path is not taken, as the end of a sentence that begins with it.
const ON_THE_NETWORK: &str = "is on a network share that belongs neither to the project nor to its trusted folders, and \
                              such a share is never looked at. Take a file on this computer, or ask the user to add the \
                              folder to the project's trusted folders in Settings.";
const FROM_A_DRIVE: &str = "depends on the current folder of a drive. Give a path relative to the workspace.";
const A_STREAM: &str = "names a stream inside a file. Give the path of a file, without a colon.";
const A_DEVICE: &str = "names a device of Windows. Give the path of a file.";
const A_BAD_LINK: &str = "goes through a link that cannot be followed. Take another path.";

/// So many links Windows follows in one path.
const MOST_LINKS: usize = 63;

/// The folders the tools may work in: the project and those that the person trusts. Each as the disk spells it:
/// absolute, through no link, and beginning with `\\?\`.
pub struct Workspace {
  root: PathBuf,
  trusted: Vec<PathBuf>,
  /// What the person has trusted since.
  added: RwLock<Vec<PathBuf>>,
}

/// Where a path leads. There need not be anything there.
#[derive(Clone, Debug)]
pub struct Place {
  /// As the disk spelled it when it was looked up. It begins with `\\?\`, so Windows takes every name in it as it is:
  /// for no device, and without dropping a dot at the end. A link that somebody puts in its way later is followed all
  /// the same, but not by [`open`].
  pub full: PathBuf,
  /// In the project from its folder, with `/` between the parts. Anywhere else whole, as people write it.
  pub shown: String,
  /// Neither in the workspace nor in a trusted folder. The door asks about it.
  pub outside: bool,
}

/// By [`Place::full`] alone: when the person trusts its folder in the meantime, it is still the same place.
impl PartialEq for Place {
  fn eq(&self, other: &Self) -> bool {
    self.full == other.full
  }
}

impl Eq for Place {}

impl Workspace {
  pub fn open(folder: &Path, trusted: &[PathBuf]) -> io::Result<Self> {
    let real = |folder: &Path| {
      let real = folder.canonicalize()?;
      match real.is_dir() {
        true => Ok(real),
        false => Err(io::Error::from(io::ErrorKind::NotADirectory)),
      }
    };
    let trusted = trusted.iter().filter_map(|folder| {
      let found = match folder.is_absolute() {
        true => real(folder),
        false => Err(io::ErrorKind::InvalidFilename.into()),
      };
      // It may be on a disk that is not there today. Then its files ask like any others.
      found
        .inspect_err(|error| tracing::warn!(%error, folder = %folder.display(), "a trusted folder is left out"))
        .ok()
    });
    Ok(Self {
      root: real(folder)?,
      trusted: trusted.collect(),
      added: RwLock::default(),
    })
  }

  /// Follows the path to where it ends. The error is for the model, and does not say whether anything is there.
  pub fn find(&self, path: &str) -> Result<Place, String> {
    let full = spelled(path, &self.root)
      .and_then(|spelled| self.followed(spelled))
      .map_err(|why| format!("`{path}` {why}"))?;
    let shown = match full.strip_prefix(&self.root) {
      Ok(inside) => {
        let parts: Vec<_> = inside.iter().map(|part| part.to_string_lossy()).collect();
        if parts.is_empty() { ".".into() } else { parts.join("/") }
      }
      Err(_) => plain(&full),
    };
    Ok(Place {
      outside: !self.holds(&full),
      full,
      shown,
    })
  }

  /// Makes a folder a part of the workspace, as [`Place::full`] spells it.
  pub(super) fn trust(&self, folder: PathBuf) {
    if !self.holds(&folder) {
      self.added.write().unwrap_or_else(PoisonError::into_inner).push(folder);
    }
  }

  /// The folders that the person has trusted since this was opened, as people write them. Whoever keeps the project's
  /// settings adds them there.
  pub fn newly_trusted(&self) -> Vec<PathBuf> {
    let added = self.added.read().unwrap_or_else(PoisonError::into_inner);
    added.iter().map(|folder| plain(folder).into()).collect()
  }

  /// Whether this place is inside only because of a folder that was trusted since.
  pub(super) fn is_newly_trusted(&self, place: &Place) -> bool {
    let mut from_the_start = iter::once(&self.root).chain(&self.trusted);
    !place.outside && !from_the_start.any(|folder| place.full.starts_with(folder))
  }

  fn folders(&self) -> Vec<PathBuf> {
    let added = self.added.read().unwrap_or_else(PoisonError::into_inner);
    let from_the_start = iter::once(&self.root).chain(&self.trusted);
    from_the_start.chain(added.iter()).cloned().collect()
  }

  fn holds(&self, full: &Path) -> bool {
    self.folders().iter().any(|folder| full.starts_with(folder))
  }

  /// Where an absolute path ends once every link on the way is followed. What is there decides that; the rest of the
  /// path is not there, so it cannot lead elsewhere.
  fn followed(&self, path: PathBuf) -> Result<PathBuf, &'static str> {
    let mut path = path;
    'links: for _ in 0..=MOST_LINKS {
      path = self.may_be_looked_at(path)?;
      // Our own folders go through no link.
      let ours = self.folders().into_iter().find(|folder| path.starts_with(folder));
      let mut there = ours.unwrap_or_else(|| top(&path));
      let rest = path.strip_prefix(&there).unwrap_or(Path::new("")).to_owned();
      let mut rest = rest.components();
      while let Some(part) = rest.next() {
        let next = there.join(part);
        let Ok(found) = next.symlink_metadata() else { break };
        if found.file_type().is_symlink() {
          let target = fs::read_link(&next).map_err(|_| A_BAD_LINK)?;
          if !is_volume(&target) {
            let target = target.to_str().ok_or(A_BAD_LINK)?;
            path = spelled(target, &there).map_err(|_| A_BAD_LINK)?;
            path.extend(rest);
            continue 'links;
          }
        }
        there = next;
      }
      let full = as_on_disk(&there, &path);
      return match is_on_the_network(&full) && !self.holds(&full) {
        true => Err(ON_THE_NETWORK),
        false => Ok(full),
      };
    }
    Err(A_BAD_LINK)
  }

  /// A path on the network has to be in one of our folders, and then begins as that is spelled.
  fn may_be_looked_at(&self, path: PathBuf) -> Result<PathBuf, &'static str> {
    if !is_on_the_network(&path) {
      return Ok(path);
    }
    let folders = self.folders();
    let ours = folders
      .iter()
      .find_map(|folder| Some(folder.join(below(&path, folder)?)));
    ours.ok_or(ON_THE_NETWORK)
  }
}

/// The absolute path that is meant, by its spelling alone, seen from the folder `base`. It touches no disk. The error is
/// one of the ends of a sentence above.
fn spelled(path: &str, base: &Path) -> Result<PathBuf, &'static str> {
  // After `\\?\` Windows takes `/` for a part of the name. Here it is the same everywhere.
  let path = path.replace('/', "\\");
  let parts = Path::new(&path);
  let mut full = match parts.components().next() {
    Some(Component::Prefix(prefix)) => match prefix.kind() {
      Prefix::Disk(_) if !parts.has_root() => return Err(FROM_A_DRIVE),
      Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => drive(char::from(letter))?,
      Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => PathBuf::from(format!(
        r"\\?\UNC\{}\{}\",
        server.to_string_lossy(),
        share.to_string_lossy()
      )),
      _ => return Err(A_DEVICE),
    },
    Some(Component::RootDir) => top(base),
    _ => base.into(),
  };
  for part in parts.components() {
    match part {
      Component::Prefix(_) | Component::RootDir | Component::CurDir => {}
      // Like Windows, before any link is followed.
      Component::ParentDir => {
        full.pop();
      }
      Component::Normal(name) => {
        let name = name.to_string_lossy();
        if name.contains(':') {
          return Err(A_STREAM);
        }
        if is_device(&name) {
          return Err(A_DEVICE);
        }
        full.push(&*name);
      }
    }
  }
  Ok(full)
}

/// The top of a drive. One that stands for a share is that share, so that it is known as one before anybody looks.
fn drive(letter: char) -> Result<PathBuf, &'static str> {
  /// In windows-sys it is behind a feature that nothing else here needs.
  const DRIVE_REMOTE: u32 = 4;
  let name: Vec<u16> = format!("{letter}:\0").encode_utf16().collect();
  let mut device = [0; 1024];
  // SAFETY: the name ends with a zero, and the buffer is as long as is said. This asks Windows' own table of names.
  let length = unsafe { QueryDosDeviceW(name.as_ptr(), device.as_mut_ptr(), device.len() as u32) };
  let device = String::from_utf16_lossy(&device[..length as usize]);
  if let Some(share) = share_behind(device.split('\0').next().unwrap_or_default()) {
    return Ok(PathBuf::from(format!(r"\\?\UNC\{share}\")));
  }
  let top: Vec<u16> = format!("{letter}:\\\0").encode_utf16().collect();
  // SAFETY: the path ends with a zero.
  match unsafe { GetDriveTypeW(top.as_ptr()) } {
    DRIVE_REMOTE => Err(ON_THE_NETWORK),
    _ => Ok(PathBuf::from(format!(r"\\?\{}:\", letter.to_ascii_uppercase()))),
  }
}

/// `server\share`, if this is what the letter of a network drive stands for.
fn share_behind(device: &str) -> Option<&str> {
  let share = match device.strip_prefix(r"\??\UNC\") {
    // Made by `subst`.
    Some(share) => share,
    // `\Device\Mup\;LanmanRedirector\;Z:000000000001a2b3\server\share`
    None => device.rsplit_once(r"\;")?.1.split_once('\\')?.1,
  };
  Some(share.trim_end_matches('\\'))
}

/// A disk that appears as a folder. It has no other name, so nothing is to be put in its place.
fn is_volume(target: &Path) -> bool {
  matches!(target.components().next(), Some(Component::Prefix(prefix))
    if matches!(prefix.kind(), Prefix::Verbatim(name) if name.to_string_lossy().starts_with("Volume{")))
}

/// The path as the disk spells it, as far as it is there: up to `there` it goes through no link.
fn as_on_disk(there: &Path, path: &Path) -> PathBuf {
  for there in there.ancestors() {
    if let Ok(mut real) = there.canonicalize() {
      real.extend(path.strip_prefix(there).into_iter().flat_map(Path::components));
      return real;
    }
  }
  path.into()
}

/// Opens a file to read it, and only if it still is where the place says: a folder on the way can have become a link
/// since. Every tool that reads one does it through this.
pub fn open(place: &Place) -> io::Result<File> {
  let file = File::open(&place.full)?;
  match final_path(&file)? == place.full {
    true => Ok(file),
    false => Err(io::Error::other("the path to it now leads somewhere else")),
  }
}

/// Where an open file really is.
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

/// Whether a folder can be offered to the person as trusted: not a whole drive, and neither their own folder nor one
/// around it.
pub(super) fn is_no_more_than_a_folder(folder: &Path) -> bool {
  let home = std::env::home_dir().and_then(|home| home.canonicalize().ok());
  folder.parent().is_some() && home.is_some_and(|home| !home.starts_with(folder))
}

/// Whether a file of this name is likely to hold keys. It asks before it is read, and a search leaves it out.
pub fn holds_keys(path: &Path) -> bool {
  let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
  let example = [".example", ".sample", ".template"]
    .iter()
    .any(|end| name.ends_with(end));
  let private = [
    "id_rsa",
    "id_dsa",
    "id_ecdsa",
    "id_ed25519",
    ".netrc",
    ".npmrc",
    ".pypirc",
  ];
  let ending = [".pem", ".pfx", ".p12", ".ppk"];
  (name == ".env" || name.starts_with(".env.")) && !example
    || private.contains(&name.as_str())
    || ending.iter().any(|end| name.ends_with(end))
}

/// A path of ours as people write it, without the `\\?\` in front.
pub fn plain(path: &Path) -> String {
  let path = path.to_string_lossy();
  match path.strip_prefix(r"\\?\UNC\") {
    Some(share) => format!(r"\\{share}"),
    None => path.strip_prefix(r"\\?\").unwrap_or(&path).to_owned(),
  }
}

/// The drive or the network share a path is on.
fn top(path: &Path) -> PathBuf {
  path.ancestors().last().unwrap_or(path).into()
}

fn is_on_the_network(full: &Path) -> bool {
  matches!(full.components().next(), Some(Component::Prefix(prefix))
    if matches!(prefix.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..)))
}

/// What of the path is left below the folder, whatever the case of the letters. The disk may tell them apart, but it is
/// not asked here.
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

/// Windows 10 also takes `nul.txt` for the device, and hardly any program could open a file of that name.
fn is_device(name: &str) -> bool {
  let stem = name.split('.').next().unwrap_or(name).trim_end().to_uppercase();
  match stem.strip_prefix("COM").or(stem.strip_prefix("LPT")) {
    Some(number) => number.chars().count() == 1 && "123456789¹²³".contains(number),
    None => matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  /// Shares that do not exist: nobody may look for them. Everything else about paths is in `tests/all/paths.rs`.
  #[test]
  fn path_on_a_network_share_is_told_by_its_spelling() {
    let open = |root: &str, trusted: &[&str]| Workspace {
      root: root.into(),
      trusted: trusted.iter().map(PathBuf::from).collect(),
      added: RwLock::default(),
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
      assert_eq!(look(&workspace, other), Err(ON_THE_NETWORK), "{other}");
    }

    let local = open(r"\\?\C:\app", &[]);
    assert_eq!(look(&local, r"\\server\share\app\a.rs"), Err(ON_THE_NETWORK));
    // A path that the network keeps from being looked at is refused by `find` as well.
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
    assert_eq!(drive('c'), Ok(PathBuf::from(r"\\?\C:\")));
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

  #[test]
  fn path_of_a_file_with_keys_is_known_by_its_name() {
    for path in [".env", "app/.ENV.local", "x/id_ed25519", "cert.PEM", ".npmrc"] {
      assert!(holds_keys(Path::new(path)), "{path}");
    }
    for path in [
      ".env.example",
      "env",
      "environment.ts",
      "id_rsa.pub",
      "keys.rs",
      ".envrc.md",
    ] {
      assert!(!holds_keys(Path::new(path)), "{path}");
    }
  }

  #[test]
  fn path_is_shown_as_people_write_it() {
    assert_eq!(plain(Path::new(r"\\?\C:\a\b")), r"C:\a\b");
    assert_eq!(plain(Path::new(r"\\?\UNC\server\share\a")), r"\\server\share\a");
    assert_eq!(plain(Path::new(r"C:\a")), r"C:\a");
  }
}
