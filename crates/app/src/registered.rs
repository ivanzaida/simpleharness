//! All of it is in the part of the registry that belongs to the person alone, so nobody has to be an administrator.

use std::ffi::{OsStr, OsString, c_void};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::Path;
use std::ptr::null_mut;

use simpleharness_link::address::{APP, SCHEME};
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};

const CLASSES: &str = r"Software\Classes";
/// Beside the program. Windows takes a picture here, and not the symbol inside of a program.
const SYMBOL: &str = "simpleharness.png";
/// No program answers to it, for a press on a notice opens an address. But without one, others have found, Windows keeps no
/// notice once its time on the screen is over.
const ACTIVATOR: &str = "{912595BE-29D1-4B0C-BD4B-512B39D074FB}";

pub trait Registry {
  /// `None` if it is not there. The value without a name is that of the key itself.
  fn read(&self, key: &str, name: &str) -> io::Result<Option<OsString>>;

  fn write(&self, key: &str, name: &str, value: &OsStr) -> io::Result<()>;
}

pub fn keep() {
  let kept = std::env::current_exe().and_then(|program| keep_in(&OfPerson, &program));
  if let Err(error) = kept {
    tracing::warn!("Windows does not take the name for our notices: {error}");
  }
}

/// Writes only what is not so already: the program can lie elsewhere than the last time.
pub fn keep_in(registry: &dyn Registry, program: &Path) -> io::Result<()> {
  for (key, name, value) in wanted(program) {
    // One that cannot be read, for it is no text, is not what we have written either.
    let is_so = matches!(registry.read(&key, name), Ok(Some(there)) if there == value);
    if !is_so {
      registry.write(&key, name, &value)?;
    }
  }
  Ok(())
}

fn wanted(program: &Path) -> [(String, &'static str, OsString); 7] {
  let (app, scheme) = (
    format!(r"{CLASSES}\AppUserModelId\{APP}"),
    format!(r"{CLASSES}\{SCHEME}"),
  );
  let quoted = |behind: &str| {
    let mut line = OsString::from("\"");
    line.push(program);
    line.push(behind);
    line
  };
  let command = format!(r"{scheme}\shell\open\command");
  [
    (app.clone(), "DisplayName", APP.into()),
    (app.clone(), "IconUri", program.with_file_name(SYMBOL).into()),
    (app, "CustomActivator", ACTIVATOR.into()),
    (scheme.clone(), "", format!("URL:{APP}").into()),
    (format!(r"{scheme}\DefaultIcon"), "", quoted("\",0")),
    (command, "", quoted("\" \"%1\"")),
    // Last of all, for with this Windows begins to follow the address.
    (scheme, "URL Protocol", OsString::new()),
  ]
}

struct OfPerson;

type Key = *mut c_void;

/// `HKEY_CURRENT_USER`, which Windows writes as a negative number of 32 bits.
fn of_person() -> Key {
  0x8000_0001_u32.cast_signed() as isize as Key
}

const REG_SZ: u32 = 1;
const RRF_RT_REG_SZ: u32 = 2;

// windows-sys has these only with a feature, for which everything that is built on it would have to be built anew.
#[link(name = "advapi32")]
unsafe extern "system" {
  fn RegGetValueW(
    key: Key,
    below: *const u16,
    name: *const u16,
    flags: u32,
    kind: *mut u32,
    value: *mut c_void,
    bytes: *mut u32,
  ) -> WIN32_ERROR;

  /// Makes the key if it is not there.
  fn RegSetKeyValueW(
    key: Key,
    below: *const u16,
    name: *const u16,
    kind: u32,
    value: *const c_void,
    bytes: u32,
  ) -> WIN32_ERROR;
}

impl Registry for OfPerson {
  fn read(&self, key: &str, name: &str) -> io::Result<Option<OsString>> {
    let (key, name) = (wide(key.as_ref()), wide(name.as_ref()));
    // Longer than any path that Windows starts a program from.
    let mut value = vec![0_u16; 64 * 1024];
    let mut bytes = size_of_val(&*value) as u32;
    // SAFETY: both texts end with a zero, and Windows writes no more than this many bytes.
    let done = unsafe {
      RegGetValueW(
        of_person(),
        key.as_ptr(),
        name.as_ptr(),
        RRF_RT_REG_SZ,
        null_mut(),
        value.as_mut_ptr().cast(),
        &mut bytes,
      )
    };
    match done {
      ERROR_SUCCESS => {
        value.truncate(bytes as usize / size_of::<u16>());
        let length = value.iter().position(|unit| *unit == 0).unwrap_or(value.len());
        Ok(Some(OsString::from_wide(&value[..length])))
      }
      ERROR_FILE_NOT_FOUND => Ok(None),
      error => Err(io::Error::from_raw_os_error(error as i32)),
    }
  }

  fn write(&self, key: &str, name: &str, value: &OsStr) -> io::Result<()> {
    let (key, name, value) = (wide(key.as_ref()), wide(name.as_ref()), wide(value));
    let bytes = size_of_val(&*value) as u32;
    // SAFETY: all three end with a zero, which is counted in the bytes, and Windows only reads them.
    let done = unsafe {
      RegSetKeyValueW(
        of_person(),
        key.as_ptr(),
        name.as_ptr(),
        REG_SZ,
        value.as_ptr().cast(),
        bytes,
      )
    };
    match done {
      ERROR_SUCCESS => Ok(()),
      error => Err(io::Error::from_raw_os_error(error as i32)),
    }
  }
}

fn wide(text: &OsStr) -> Vec<u16> {
  text.encode_wide().chain([0]).collect()
}

#[cfg(test)]
mod tests {
  use std::cell::RefCell;
  use std::collections::BTreeMap;

  use super::*;

  #[derive(Default)]
  struct Played {
    values: RefCell<BTreeMap<(String, String), OsString>>,
    written: RefCell<Vec<String>>,
    refuses: bool,
    has_no_texts: bool,
  }

  impl Registry for Played {
    fn read(&self, key: &str, name: &str) -> io::Result<Option<OsString>> {
      if self.has_no_texts {
        return Err(io::ErrorKind::Unsupported.into());
      }
      Ok(self.values.borrow().get(&(key.into(), name.into())).cloned())
    }

    fn write(&self, key: &str, name: &str, value: &OsStr) -> io::Result<()> {
      if self.refuses {
        return Err(io::ErrorKind::PermissionDenied.into());
      }
      self.written.borrow_mut().push(format!(r"{key}\{name}"));
      self.values.borrow_mut().insert((key.into(), name.into()), value.into());
      Ok(())
    }
  }

  #[test]
  fn registered_is_the_path_of_the_program_and_again_when_that_has_moved() {
    let registry = Played::default();
    let first = Path::new(r"E:\a folder\open\1\simpleharness.exe");
    keep_in(&registry, first).unwrap();
    let values = registry.values.borrow().clone();
    let of = |key: &str, name: &str| values[&(key.to_owned(), name.to_owned())].to_str().unwrap();
    let app = r"Software\Classes\AppUserModelId\simpleharness";
    assert_eq!(of(app, "DisplayName"), "simpleharness");
    assert_eq!(of(app, "IconUri"), r"E:\a folder\open\1\simpleharness.png");
    let activator = of(app, "CustomActivator");
    assert!(activator.len() == 38 && activator.starts_with('{') && activator.ends_with('}'));
    let scheme = r"Software\Classes\simpleharness";
    assert_eq!(of(scheme, ""), "URL:simpleharness");
    assert_eq!(of(scheme, "URL Protocol"), "");
    assert_eq!(
      of(&format!(r"{scheme}\DefaultIcon"), ""),
      r#""E:\a folder\open\1\simpleharness.exe",0"#
    );
    assert_eq!(
      of(&format!(r"{scheme}\shell\open\command"), ""),
      r#""E:\a folder\open\1\simpleharness.exe" "%1""#
    );
    assert_eq!(values.len(), 7);

    registry.written.borrow_mut().clear();
    keep_in(&registry, first).unwrap();
    assert!(registry.written.borrow().is_empty());
    keep_in(&registry, Path::new(r"E:\2\simpleharness.exe")).unwrap();
    let paths = [
      format!(r"{app}\IconUri"),
      format!(r"{scheme}\DefaultIcon\"),
      format!(r"{scheme}\shell\open\command\"),
    ];
    assert_eq!(*registry.written.borrow(), paths);
  }

  #[test]
  fn registered_takes_the_place_of_what_is_no_text() {
    let registry = Played {
      has_no_texts: true,
      ..Played::default()
    };
    keep_in(&registry, Path::new(r"E:\simpleharness.exe")).unwrap();
    assert_eq!(registry.values.borrow().len(), 7);
  }

  #[test]
  fn registered_nothing_is_an_error_that_the_app_survives() {
    let registry = Played {
      refuses: true,
      ..Played::default()
    };
    assert!(keep_in(&registry, Path::new(r"E:\simpleharness.exe")).is_err());
    assert!(registry.values.borrow().is_empty());
  }

  /// It only reads, and what every Windows has.
  #[test]
  fn registered_is_read_as_it_is_there() {
    let said = OfPerson.read(r"Control Panel\Mouse", "MouseSpeed").unwrap();
    let said = said.expect("Windows makes it for everybody").into_string().unwrap();
    assert!(said.parse::<u8>().is_ok(), "{said}");
    assert_eq!(OfPerson.read(r"Control Panel\Mouse", "no such name").unwrap(), None);
    assert_eq!(OfPerson.read(r"Software\no such key", "").unwrap(), None);
  }
}
