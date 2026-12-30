use std::ffi::{CStr, OsStr, c_int, c_void};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use objc2_core_foundation::{CFBundle, CFString, CFURL};
use objc2_foundation::{NSFileManager, NSString};

/// Where a file is chosen. It is a program of its own, and its window belongs to the app that asks for the file.
const PICKER: &str = "com.apple.appkit.xpc.openAndSavePanelService";
const CORE: &str = "/System/Library/CoreServices";

/// `None` once it has ended.
pub fn file_of(process: u32) -> Option<PathBuf> {
  let mut path = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
  // SAFETY: the buffer is as long as is said.
  let length = unsafe { libc::proc_pidpath(process as c_int, path.as_mut_ptr().cast(), path.len() as u32) };
  let length = usize::try_from(length).ok().filter(|length| *length > 0)?;
  Some(PathBuf::from(OsStr::from_bytes(&path[..length])))
}

/// The app itself, also for what it lets do by a program of the system.
pub fn works_for(process: u32) -> u32 {
  let is_a_picker = file_of(process).is_some_and(|file| {
    let service = as_seen(&file).starts_with("/System/Library");
    service
      && file
        .components()
        .any(|part| part.as_os_str().to_str() == Some(&*format!("{PICKER}.xpc")))
  });
  match is_a_picker {
    true => responsible_for(process).unwrap_or(process),
    false => process,
  }
}

fn responsible_for(process: u32) -> Option<u32> {
  type Asks = unsafe extern "C" fn(c_int) -> c_int;
  static ASKS: LazyLock<Option<Asks>> = LazyLock::new(|| {
    let name: &CStr = c"responsibility_get_pid_responsible_for_pid";
    // SAFETY: the name ends with a zero. No header has this function, so it may be missing one day.
    let found = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
    // SAFETY: that is what it takes and gives.
    (!found.is_null()).then(|| unsafe { std::mem::transmute::<*mut c_void, Asks>(found) })
  });
  let asks = (*ASKS)?;
  // SAFETY: any number may be asked about.
  u32::try_from(unsafe { asks(process as c_int) })
    .ok()
    .filter(|process| *process > 0)
}

/// The innermost one, for an app can hold others that somebody else has made.
pub fn around(file: &Path) -> Option<&Path> {
  let folder = file.parent().filter(|folder| folder.ends_with("Contents/MacOS"))?;
  folder.parent()?.parent().filter(|bundle| is_one(bundle))
}

pub fn is_one(path: &Path) -> bool {
  path
    .extension()
    .is_some_and(|ending| ending.eq_ignore_ascii_case("app"))
}

/// macOS keeps some of its own apps on another disk, to renew them without the rest, and shows them where the others are.
fn as_seen(file: &Path) -> PathBuf {
  let places = ["/System/Volumes/Preboot/Cryptexes", "/System/Cryptexes"];
  let kept = places.iter().find_map(|place| file.strip_prefix(place).ok());
  kept.map_or_else(
    || file.into(),
    |rest| Path::new("/").join(rest.iter().skip(1).collect::<PathBuf>()),
  )
}

/// Such as the Dock, the menu bar, the notifications, the lock screen and whatever asks for a password or a permission.
pub fn is_of_the_system(file: &Path) -> bool {
  let file = as_seen(file);
  let is_an_app = ["Finder.app", "Applications"]
    .iter()
    .any(|app| file.starts_with(Path::new(CORE).join(app)));
  let is_in = |folder: &str| file.starts_with(folder);
  !is_an_app && (is_in("/System/Library") || is_in("/usr") && !is_in("/usr/local"))
}

pub fn is_finder(file: &Path) -> bool {
  as_seen(file).starts_with(Path::new(CORE).join("Finder.app"))
}

pub fn finder() -> PathBuf {
  Path::new(CORE).join("Finder.app")
}

/// By one of the keys of its `Info.plist`.
pub fn says(bundle: &Path, key: &str) -> Option<String> {
  let url = CFURL::from_directory_path(bundle)?;
  // Asked for in this way it is read each time, so an app that has been renewed says what is new.
  let about = CFBundle::info_dictionary_in_directory(Some(&url))?;
  // SAFETY: the keys of such a file are texts.
  let about = unsafe { about.cast_unchecked::<CFString, objc2_core_foundation::CFType>() };
  let value = about.get(&CFString::from_str(key))?;
  let value = value.downcast_ref::<CFString>()?.to_string();
  (!value.trim().is_empty()).then_some(value)
}

/// In the language of the person, without its ending.
pub fn shown_name(bundle: &Path) -> Option<String> {
  let path = NSString::from_str(bundle.to_str()?);
  let name = NSFileManager::defaultManager().displayNameAtPath(&path).to_string();
  let name = name.strip_suffix(".app").unwrap_or(&name).trim();
  (!name.is_empty()).then(|| name.into())
}

pub fn file_in(bundle: &Path) -> Option<PathBuf> {
  let name = says(bundle, "CFBundleExecutable")?;
  let is_a_name = !name.contains('/') && name != "..";
  is_a_name.then(|| bundle.join("Contents/MacOS").join(name))
}

/// Draws its pages as Chrome does, which has nothing to say of them until somebody asks for it.
pub fn is_chromium(bundle: &Path) -> bool {
  let frameworks = bundle.join("Contents/Frameworks");
  let Ok(found) = std::fs::read_dir(frameworks) else {
    return false;
  };
  let mut found = found.flatten().map(|entry| entry.path());
  found.any(|framework| {
    let is_one = framework.extension().is_some_and(|ending| ending == "framework");
    is_one && has_icu(&framework)
  })
}

fn has_icu(framework: &Path) -> bool {
  const DATA: &str = "Resources/icudtl.dat";
  let current = framework.join("Versions/Current");
  [framework, &current].iter().any(|folder| folder.join(DATA).is_file())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn hands_tell_an_app_from_a_part_of_macos() {
    let finder = finder();
    let is = |path: &str| is_of_the_system(Path::new(path));
    assert!(!is_of_the_system(&finder.join("Contents/MacOS/Finder")) && is_finder(&finder));
    assert!(!is("/System/Applications/Calculator.app"));
    assert!(!is(
      "/System/Volumes/Preboot/Cryptexes/App/System/Applications/Safari.app"
    ));
    assert!(!is("/System/Library/CoreServices/Applications/Archive Utility.app"));
    assert!(is("/System/Library/CoreServices/Dock.app/Contents/MacOS/Dock"));
    assert!(is(
      "/System/Volumes/Preboot/Cryptexes/OS/System/Library/Frameworks/WebKit.framework/x"
    ));
    assert!(is("/usr/libexec/coreautha") && !is("/usr/local/bin/tool"));
  }

  #[test]
  fn hands_find_the_app_around_a_program() {
    let app = |file: &str| around(Path::new(file)).map(Path::to_path_buf);
    let outer = "/Applications/A.app";
    assert_eq!(app("/Applications/A.app/Contents/MacOS/A"), Some(outer.into()));
    let inner = "/Applications/A.app/Contents/Frameworks/A Helper.app";
    assert_eq!(app(&format!("{inner}/Contents/MacOS/A Helper")), Some(inner.into()));
    assert_eq!(app("/Applications/A.app/Contents/Resources/tool"), None);
    assert_eq!(app("/usr/local/bin/tool"), None);
  }

  #[test]
  fn hands_read_what_an_app_says_of_itself() {
    let finder = finder();
    assert_eq!(says(&finder, "CFBundleIdentifier").as_deref(), Some("com.apple.finder"));
    assert_eq!(file_in(&finder), Some(finder.join("Contents/MacOS/Finder")));
    assert!(shown_name(&finder).is_some() && says(&finder, "NotThere").is_none());
    assert_eq!(file_of(std::process::id()), std::env::current_exe().ok());
  }
}
