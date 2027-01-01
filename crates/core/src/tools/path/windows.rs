use std::ffi::{OsString, c_void};
use std::fs::{self, DirEntry, File};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, PathBuf, Prefix};
use std::{ptr, slice};

use windows_sys::Win32::Storage::FileSystem::{
  BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM, FILE_ATTRIBUTE_TAG_INFO,
  FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_NAME_NORMALIZED, FileAttributeTagInfo, GetDriveTypeW,
  GetFileInformationByHandle, GetFileInformationByHandleEx, GetFinalPathNameByHandleW, GetLogicalDrives,
  QueryDosDeviceW, VOLUME_NAME_DOS,
};
use windows_sys::Win32::UI::Shell::{
  FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Profile, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath,
};
use windows_sys::core::GUID;

use super::{NoPlace, top, walked};

pub const NAME: &str = "Windows";
pub const WITHOUT_A_STREAM: &str = ", without a colon";

pub fn refused(name: &str) -> Option<NoPlace> {
  match name {
    name if name.contains(':') => Some(NoPlace::AStream),
    name if is_device(name) => Some(NoPlace::ADevice),
    _ => None,
  }
}

pub fn as_the_disk_has_it(path: &Path) -> io::Result<PathBuf> {
  path.canonicalize()
}

/// `None` if a link leads elsewhere.
pub fn open_there(path: &Path) -> io::Result<Option<File>> {
  let file = File::open(path)?;
  Ok((final_path(&file)? == path).then_some(file))
}

/// It touches no disk.
pub fn spelled(path: &str, base: &Path) -> Result<PathBuf, NoPlace> {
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
pub fn is_volume(target: &Path) -> bool {
  let mut parts = target.components();
  let begins = matches!(parts.next(), Some(Component::Prefix(prefix))
    if matches!(prefix.kind(), Prefix::Verbatim(name) if name.to_string_lossy().starts_with("Volume{")));
  begins && parts.all(|part| part == Component::RootDir)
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

/// Not by `USERPROFILE`, which whoever starts us can set to anything.
pub fn home() -> Option<PathBuf> {
  known_folder(&FOLDERID_Profile)
}

/// The desktop and the like, without a look at whether they are there.
pub fn own_folders() -> Vec<PathBuf> {
  let own = [FOLDERID_Desktop, FOLDERID_Documents];
  own.iter().filter_map(known_folder).collect()
}

/// From Windows' own table, which asks no disk and no server.
pub fn drives() -> Vec<PathBuf> {
  // SAFETY: it takes nothing and gives a number.
  let there = unsafe { GetLogicalDrives() };
  let letters = (b'A'..=b'Z').enumerate().filter(|(at, _)| there & 1 << at != 0);
  letters
    .map(|(_, letter)| format!(r"{}:\", char::from(letter)).into())
    .collect()
}

pub fn asks_the_person(_: &Path) -> bool {
  false
}

pub fn is_hidden(entry: &DirEntry) -> bool {
  let hidden = FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM;
  entry
    .metadata()
    .is_ok_and(|found| found.file_attributes() & hidden != 0)
}

pub fn can_be_named(name: &str) -> bool {
  let is_refused = |letter: char| letter.is_control() || r#"<>:"/\|?*"#.contains(letter);
  !name.is_empty() && !name.ends_with(['.', ' ']) && !name.contains(is_refused) && !is_device(name)
}

fn known_folder(which: &GUID) -> Option<PathBuf> {
  // In windows-sys it is behind a feature that nothing else here needs.
  #[link(name = "ole32")]
  unsafe extern "system" {
    fn CoTaskMemFree(memory: *const c_void);
  }
  let mut path = ptr::null_mut();
  // SAFETY: `path` is null or, if all went well, a text that ends with a zero. Either way it is ours to free.
  unsafe {
    // Without a look at whether it is there: it can be on a server that is off.
    let failed = SHGetKnownFolderPath(which, KF_FLAG_DONT_VERIFY as u32, ptr::null_mut(), &mut path);
    let folder = (failed == 0 && !path.is_null()).then(|| {
      let length = (0..).take_while(|&at| *path.add(at) != 0).count();
      OsString::from_wide(slice::from_raw_parts(path, length)).into()
    });
    CoTaskMemFree(path.cast());
    folder
  }
}

pub fn disk_of(path: &Path) -> &Path {
  path.ancestors().last().unwrap_or(path)
}

pub fn is_volume_in_a_folder(folder: &Path) -> bool {
  // With a `\\` at its end Windows would look behind it.
  let folder: PathBuf = folder.components().collect();
  fs::read_link(folder).is_ok_and(|target| is_volume(&target))
}

/// It is the same by whichever way one comes to the folder: `\\localhost\C$\Users` is another name for `C:\Users`, and
/// nothing in the two says so.
#[derive(PartialEq, Eq)]
pub struct Identity {
  disk: u32,
  folder: u64,
}

impl Identity {
  /// `None` if it is not there, or on a disk that numbers nothing.
  pub fn of(folder: &Path) -> Option<Self> {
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

pub fn is_on_the_network(full: &Path) -> bool {
  matches!(full.components().next(), Some(Component::Prefix(prefix))
    if matches!(prefix.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..)))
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
  use std::sync::{Arc, RwLock};

  use simpleharness_link::project::FolderKind;
  use tokio::sync::watch;

  use super::super::{OwnData, Workspace, is_no_more_than_a_folder, kind_beside, kind_of};
  use super::*;

  #[test]
  fn path_of_what_a_move_has_left_is_known_while_its_disk_is_away() {
    let away = ('d'..='z').find(|letter| !Path::new(&format!(r"{letter}:\")).exists());
    let Some(away) = away else { return };
    let data = OwnData::new(r"C:\data", vec![format!(r"{away}:\left\data").into()]);
    let spelled = format!(r"\\?\{}:\left\data", away.to_ascii_uppercase());
    assert_eq!(data.all()[1], PathBuf::from(spelled));
  }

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
      made: RwLock::default(),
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
          "tools::path::system::tests::path_of_the_persons_folder_is_known_whatever_the_environment_says",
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
  fn path_is_shown_as_people_write_it() {
    assert_eq!(plain(Path::new(r"\\?\C:\a\b")), r"C:\a\b");
    assert_eq!(plain(Path::new(r"\\?\UNC\server\share\a")), r"\\server\share\a");
    assert_eq!(plain(Path::new(r"C:\a")), r"C:\a");
  }
}
