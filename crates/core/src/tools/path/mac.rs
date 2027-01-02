use std::ffi::{CStr, OsStr, OsString};
use std::fs::{self, DirEntry, File};
use std::io;
use std::os::macos::fs::MetadataExt as _;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::ptr;

use super::{NoPlace, below, walked};

pub const NAME: &str = "macOS";
pub const WITHOUT_A_STREAM: &str = " alone";

/// The disk with all that can be written has a place of its own, and most of it appears at the top as well.
const DATA: &str = "/System/Volumes/Data";
/// What begins with one of these is a device, or another way to say a path that goes around `O_NOFOLLOW_ANY` or the names.
const NO_FILES: [&str; 5] = ["dev", ".vol", ".file", ".nofollow", ".resolve"];

pub fn spelled(path: &str, base: &Path) -> Result<PathBuf, NoPlace> {
  let parts = Path::new(path);
  let top = Path::new("/");
  let from = if parts.has_root() { top } else { base };
  let full = walked(from.into(), top, parts)?;
  let first = full.iter().nth(1).map(|name| name.to_string_lossy().to_lowercase());
  match first.is_some_and(|first| NO_FILES.contains(&&*first)) {
    true => Err(NoPlace::ADevice),
    false => Ok(full),
  }
}

pub fn refused(name: &str) -> Option<NoPlace> {
  name.eq_ignore_ascii_case("..namedfork").then_some(NoPlace::AStream)
}

/// A name for a device alone: here they are all in a folder of their own.
pub(crate) fn is_device(_: &str) -> bool {
  false
}

pub(crate) fn is_junction(_: &Path) -> bool {
  false
}

/// A disk has a folder here, and no link leads to it.
pub fn is_volume(_: &Path) -> bool {
  false
}

/// `realpath` keeps both names of what is on the disk with [`DATA`].
pub fn as_the_disk_has_it(path: &Path) -> io::Result<PathBuf> {
  let real = path.canonicalize()?;
  let Ok(rest) = real.strip_prefix(DATA) else {
    return Ok(real);
  };
  let short = Path::new("/").join(rest);
  let is_same = short != Path::new("/") && Identity::of(&short).is_some_and(|short| Identity::of(&real) == Some(short));
  Ok(if is_same { short } else { real })
}

/// `None` if a link leads elsewhere.
pub fn open_there(path: &Path) -> io::Result<Option<File>> {
  let mut options = File::options();
  options.read(true);
  match open_real(path, &mut options) {
    Err(error) if error.raw_os_error() == Some(libc::ELOOP) => Ok(None),
    opened => opened.map(Some),
  }
}

/// Through no link. A pipe or a device is refused: to open one can wait for ever, or begin something.
pub(in crate::tools) fn open_real(path: &Path, options: &mut fs::OpenOptions) -> io::Result<File> {
  let flags = libc::O_NOFOLLOW_ANY | libc::O_NONBLOCK | libc::O_NOCTTY;
  let file = options.custom_flags(flags).open(path)?;
  let kind = file.metadata()?.file_type();
  match kind {
    kind if kind.is_file() => Ok(file),
    kind if kind.is_dir() => Err(io::ErrorKind::IsADirectory.into()),
    _ => Err(io::Error::new(io::ErrorKind::InvalidInput, "it is no file")),
  }
}

/// Not by `HOME`, which whoever starts us can set to anything.
pub fn home() -> Option<PathBuf> {
  let mut room = vec![0; 4096];
  // SAFETY: it is made of numbers and pointers, for which zero is a value.
  let mut person: libc::passwd = unsafe { std::mem::zeroed() };
  let mut found = ptr::null_mut();
  // SAFETY: the buffer is as long as is said, and all three outlive the call.
  let failed = unsafe { libc::getpwuid_r(libc::geteuid(), &mut person, room.as_mut_ptr(), room.len(), &mut found) };
  if failed != 0 || found.is_null() || person.pw_dir.is_null() {
    return None;
  }
  // SAFETY: it ends with a zero and is in `room`, which is still there.
  let home = unsafe { CStr::from_ptr(person.pw_dir) };
  let home = PathBuf::from(OsStr::from_bytes(home.to_bytes()));
  home.is_absolute().then_some(home)
}

/// The desktop and the like, without a look at whether they are there.
pub fn own_folders() -> Vec<PathBuf> {
  let home = home();
  let own = home
    .iter()
    .flat_map(|home| ["Desktop", "Documents"].map(|name| home.join(name)));
  own.collect()
}

pub fn drives() -> Vec<PathBuf> {
  let volumes = Path::new("/Volumes");
  let mut drives: Vec<_> = mounted().into_iter().map(|disk| disk.at).collect();
  drives.retain(|at| at.parent() == Some(volumes));
  drives.sort_unstable();
  drives.insert(0, "/".into());
  drives
}

/// For a look into it macOS asks on the screen of this Mac first, and the look waits for the answer. A disk can also be on a server.
pub fn asks_the_person(folder: &Path) -> bool {
  let (Some(above), Some(name)) = (folder.parent(), folder.file_name()) else {
    return false;
  };
  const ASKED_FOR: [&str; 7] = [
    "Desktop",
    "Documents",
    "Downloads",
    "Library",
    "Movies",
    "Music",
    "Pictures",
  ];
  above == Path::new("/Volumes")
    || ASKED_FOR.iter().any(|asked| name == *asked)
      && home().is_some_and(|home| Identity::of(&home) == Identity::of(above))
}

pub fn is_hidden(entry: &DirEntry) -> bool {
  entry.file_name().as_bytes().starts_with(b".")
    || entry
      .metadata()
      .is_ok_and(|found| found.st_flags() & libc::UF_HIDDEN != 0)
}

/// What is hidden can be called so, too.
pub fn can_be_named(name: &str) -> bool {
  !matches!(name, "" | "." | "..") && !name.contains('/') && !name.contains(char::is_control)
}

pub fn is_volume_in_a_folder(folder: &Path) -> bool {
  let is_it = |disk: &Mounted| {
    disk.at == folder
      || disk
        .at
        .strip_prefix(DATA)
        .is_ok_and(|rest| Path::new("/").join(rest) == folder)
  };
  folder == Path::new("/Volumes") || mounted().iter().any(is_it)
}

/// The folder that is gone when the disk is not there.
pub fn disk_of(path: &Path) -> &Path {
  let volumes = Path::new("/Volumes");
  let mut around = path.ancestors();
  let volume = around.find(|folder| folder.parent() == Some(volumes));
  volume.unwrap_or(Path::new("/"))
}

/// Also a folder that brings such a disk as soon as somebody looks at it.
pub fn is_on_the_network(full: &Path) -> bool {
  let around = mounted().into_iter().filter(|disk| below(full, &disk.at).is_some());
  let nearest = around.max_by_key(|disk| disk.at.components().count());
  nearest.is_some_and(|disk| !disk.is_local)
}

struct Mounted {
  at: PathBuf,
  is_local: bool,
}

/// The system answers from its own table and asks no disk and no server.
fn mounted() -> Vec<Mounted> {
  // One can come in between the two calls.
  const MORE: usize = 8;
  // SAFETY: without a place to write to it only counts.
  let count = unsafe { libc::getfsstat(ptr::null_mut(), 0, libc::MNT_NOWAIT) };
  let room = usize::try_from(count).unwrap_or_default() + MORE;
  let mut found = Vec::<libc::statfs>::with_capacity(room);
  let size = i32::try_from(room * size_of::<libc::statfs>()).unwrap_or_default();
  // SAFETY: there is room for as many bytes as is said, and as many entries as it answers are filled.
  unsafe {
    let count = libc::getfsstat(found.as_mut_ptr(), size, libc::MNT_NOWAIT);
    found.set_len(usize::try_from(count).unwrap_or_default().min(room));
  }
  let disks = found.iter().map(|disk| {
    let name = disk.f_mntonname.iter().take_while(|letter| **letter != 0);
    let name: Vec<u8> = name.map(|letter| letter.cast_unsigned()).collect();
    Mounted {
      at: OsString::from_vec(name).into(),
      is_local: disk.f_flags & libc::MNT_LOCAL as u32 != 0,
    }
  });
  disks.collect()
}

/// It is the same by whichever way one comes to the folder.
#[derive(PartialEq, Eq)]
pub struct Identity {
  disk: u64,
  folder: u64,
}

impl Identity {
  /// `None` if it is not there.
  pub fn of(folder: &Path) -> Option<Self> {
    let found = folder.symlink_metadata().ok()?;
    Some(Self {
      disk: found.dev(),
      folder: found.ino(),
    })
  }
}

/// As people write it, which here is as it is.
pub fn plain(path: &Path) -> String {
  path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
  use std::os::unix::fs::symlink;
  use std::process::Command;

  use simpleharness_link::project::FolderKind;

  use super::super::{OwnData, Workspace, is_no_more_than_a_folder, kind_beside, kind_of, open};
  use super::*;

  fn real_folder() -> (tempfile::TempDir, PathBuf) {
    let place = tempfile::tempdir().unwrap();
    let real = as_the_disk_has_it(place.path()).unwrap();
    (place, real)
  }

  #[test]
  fn path_is_one_place_in_every_spelling() {
    let (_place, top) = real_folder();
    let app = top.join("App");
    fs::create_dir_all(app.join("Src")).unwrap();
    fs::write(app.join("Src/\u{dc}ber.rs"), "").unwrap();
    symlink("Src", app.join("link")).unwrap();
    symlink(&top, app.join("out")).unwrap();
    let workspace = Workspace::open(&app, &[], None).unwrap();
    let full = app.join("Src/\u{dc}ber.rs");
    let whole = app.to_str().unwrap();
    for path in [
      "Src/\u{dc}ber.rs",
      "./Src//none/../\u{dc}ber.rs",
      "src/U\u{308}BER.RS",
      "link/\u{fc}ber.rs",
      "out/app/src/\u{fc}ber.rs",
      &format!("{whole}/Src/\u{dc}ber.rs"),
      &format!("{DATA}{whole}/Src/\u{dc}ber.rs"),
      &format!(
        "{}/src/\u{dc}ber.rs",
        whole.replacen("/private/", "/", 1).to_uppercase()
      ),
    ] {
      let place = workspace.find(path).unwrap();
      assert_eq!((&place.full, place.outside), (&full, false), "{path}");
      assert_eq!(place.shown, "Src/\u{dc}ber.rs", "{path}");
      open(&place).unwrap();
    }
    for path in ["../App-old/a.rs", "out/other/a.rs", "/etc/hosts"] {
      assert!(workspace.find(path).unwrap().outside, "{path}");
    }
    // Here these are letters like any others.
    for name in [r"Src\a.rs", "a:b.rs", "nul"] {
      assert_eq!(workspace.find(name).unwrap().full, app.join(name));
    }
  }

  #[test]
  fn path_of_our_own_data_is_known_by_its_other_name() {
    let (_place, top) = real_folder();
    let data = top.join("data");
    fs::create_dir(&data).unwrap();
    let workspace = Workspace::open(&top, &[], Some(&OwnData::new(&data, Vec::new()))).unwrap();
    for path in ["data/a".into(), format!("{DATA}{}/DATA/a", top.display())] {
      let place = workspace.find(&path).unwrap();
      assert!(workspace.is_data(&place.full) && place.outside, "{path}");
    }
  }

  #[test]
  fn path_of_what_is_no_file_is_refused() {
    let (_place, top) = real_folder();
    symlink("/dev/null", top.join("nothing")).unwrap();
    let workspace = Workspace::open(&top, &[], None).unwrap();
    for path in [
      "/dev/null",
      "/DEV/fd/0",
      "/.vol/1/2",
      "/.nofollow/etc/hosts",
      "/.resolve/1/etc/hosts",
      "/x/../dev/null",
    ] {
      let refusal = workspace.find(path).unwrap_err();
      assert!(refusal.contains("a device of macOS"), "{path}: {refusal}");
    }
    assert!(workspace.find("nothing").is_err());
    let refusal = workspace.find("a.txt/..namedfork/rsrc").unwrap_err();
    assert!(refusal.contains("a stream"), "{refusal}");

    let made = Command::new("mkfifo").arg(top.join("pipe")).status();
    assert!(made.unwrap().success());
    // It would wait until somebody writes into it.
    let error = open(&workspace.find("pipe").unwrap()).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    fs::create_dir(top.join("folder")).unwrap();
    let error = open(&workspace.find("folder").unwrap()).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::IsADirectory);
  }

  #[test]
  fn path_that_has_become_a_link_is_not_opened() {
    let (_place, top) = real_folder();
    let (app, elsewhere) = (top.join("app"), top.join("elsewhere"));
    for folder in [&app, &elsewhere] {
      fs::create_dir_all(folder.join("src")).unwrap();
      fs::write(folder.join("src/a.txt"), "").unwrap();
    }
    let place = Workspace::open(&app, &[], None).unwrap().find("src/a.txt").unwrap();
    open(&place).unwrap();
    fs::remove_dir_all(app.join("src")).unwrap();
    symlink(elsewhere.join("src"), app.join("src")).unwrap();
    assert!(open_there(&place.full).unwrap().is_none());
    assert!(open(&place).is_err());
  }

  #[test]
  fn path_of_a_folder_says_how_much_is_in_it() {
    let (_place, top) = real_folder();
    let (home, link) = (top.join("Users/me"), top.join("link"));
    for folder in [home.join("films"), top.join("Users/other")] {
      fs::create_dir_all(folder).unwrap();
    }
    symlink(&home, &link).unwrap();
    let text = home.to_str().unwrap();
    for home in [
      text,
      &text.to_uppercase(),
      &format!("{DATA}{text}"),
      link.to_str().unwrap(),
    ] {
      let kind = |folder: &str| kind_beside(&top.join(folder), Some(Path::new(home)));
      assert_eq!(
        [
          "Users/me",
          "Users",
          "",
          "Users/me/films",
          "Users/other",
          "Users/me/none"
        ]
        .map(kind),
        [
          FolderKind::Home,
          FolderKind::AroundHome,
          FolderKind::AroundHome,
          FolderKind::Ordinary,
          FolderKind::Ordinary,
          FolderKind::Ordinary
        ],
        "with {home}"
      );
    }
    for disk in ["/", "/Volumes", DATA] {
      assert_eq!(kind_beside(Path::new(disk), Some(&home)), FolderKind::Drive, "{disk}");
    }
    assert_eq!(kind_beside(&home.join("films"), None), FolderKind::Home);
  }

  #[test]
  fn path_of_a_folder_that_is_too_much_to_trust_is_known() {
    let home = as_the_disk_has_it(&home().unwrap()).unwrap();
    for folder in home.ancestors() {
      assert!(!is_no_more_than_a_folder(folder), "{}", folder.display());
    }
    assert!(is_no_more_than_a_folder(&home.join("films")));
  }

  /// An environment belongs to a whole process, so this goes on in one of its own.
  #[test]
  fn path_of_the_persons_folder_is_known_whatever_the_environment_says() {
    let Some(own) = std::env::var_os("THE_PERSONS_FOLDER") else {
      let elsewhere = tempfile::tempdir().unwrap();
      let ran = Command::new(std::env::current_exe().unwrap())
        .args([
          "--exact",
          "tools::path::system::tests::path_of_the_persons_folder_is_known_whatever_the_environment_says",
        ])
        .env("THE_PERSONS_FOLDER", home().unwrap())
        .env("HOME", elsewhere.path())
        .output()
        .unwrap();
      let said = String::from_utf8_lossy(&ran.stdout);
      assert!(ran.status.success() && said.contains("1 passed"), "{said}");
      return;
    };
    let kind = |folder: &Path| kind_of(&as_the_disk_has_it(folder).unwrap());
    let elsewhere = std::env::home_dir().unwrap();
    assert_ne!(elsewhere, own);
    assert_eq!(kind(own.as_ref()), FolderKind::Home);
    assert_eq!(kind(&elsewhere), FolderKind::Ordinary);
  }

  #[test]
  fn path_on_the_network_is_told_by_the_table_of_disks() {
    let disks = mounted();
    assert!(disks.iter().any(|disk| disk.at == Path::new("/") && disk.is_local));
    let home = home().unwrap();
    for own in [Path::new("/"), &home, &home.join("none")] {
      assert!(!is_on_the_network(own), "{}", own.display());
    }
    // Most have at least the folder for the homes of a company.
    for disk in disks.iter().filter(|disk| !disk.is_local) {
      assert!(is_on_the_network(&disk.at.join("a")), "{}", disk.at.display());
      let refusal = Workspace::open(&home, &[], None)
        .unwrap()
        .find(disk.at.join("a").to_str().unwrap());
      assert!(refusal.unwrap_err().contains("network share"));
    }
  }
}
