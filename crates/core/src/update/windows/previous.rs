use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::ptr;

use semver::Version;

use super::super::record::{PREVIOUS, name_of_package};
use super::{until_zero, wide};

type Handle = u32;

/// It stands in `installer/simpleharness.wxs` and never changes.
const OF_ALL_VERSIONS: &str = "{3A8420CB-17A3-41CE-B0F2-24213AAB8A2E}";
const MSIDBOPEN_READONLY: *const u16 = ptr::null();

#[link(name = "msi", kind = "raw-dylib")]
unsafe extern "system" {
  fn MsiEnumRelatedProductsW(upgrade_code: *const u16, reserved: u32, index: u32, product: *mut u16) -> u32;
  fn MsiGetProductInfoW(product: *const u16, what: *const u16, value: *mut u16, units: *mut u32) -> u32;
  fn MsiOpenDatabaseW(file: *const u16, mode: *const u16, database: *mut Handle) -> u32;
  fn MsiDatabaseOpenViewW(database: Handle, query: *const u16, view: *mut Handle) -> u32;
  fn MsiViewExecute(view: Handle, record: Handle) -> u32;
  fn MsiViewFetch(view: Handle, record: *mut Handle) -> u32;
  fn MsiRecordGetStringW(record: Handle, field: u32, value: *mut u16, units: *mut u32) -> u32;
  fn MsiRecordDataSize(record: Handle, field: u32) -> u32;
  fn MsiCloseHandle(handle: Handle) -> u32;
}

/// Fails if there is no way back from the next version to this one.
pub fn keeps(folder: &Path) -> io::Result<()> {
  let version = Version::parse(env!("CARGO_PKG_VERSION")).map_err(io::Error::other)?;
  keeps_one_of(&folder.join(PREVIOUS), &version, packages_of_windows)
}

fn keeps_one_of(folder: &Path, version: &Version, others: impl FnOnce() -> Vec<PathBuf>) -> io::Result<()> {
  fs::create_dir_all(folder)?;
  let kept = folder.join(name_of_package(version));
  if !installs(&kept, version) {
    let new = folder.join("new.msi");
    let copies = |package: &PathBuf| fs::copy(package, &new).is_ok() && installs(&new, version);
    if !others().iter().any(copies) {
      let _ = fs::remove_file(&new);
      let why = format!("no package of version {version} is left on this computer");
      return Err(io::Error::new(io::ErrorKind::NotFound, why));
    }
    fs::rename(new, &kept)?;
  }
  for old in fs::read_dir(folder)?.flatten() {
    if old.path() != kept {
      let _ = fs::remove_file(old.path());
    }
  }
  Ok(())
}

/// The one that the person has opened, and the copy that Windows has made of it for itself. Neither has to be there, and nobody says
/// that the copy is whole.
fn packages_of_windows() -> Vec<PathBuf> {
  let Some(product) = installed_product(OF_ALL_VERSIONS) else {
    return Vec::new();
  };
  let info = |what| product_info(&product, what).map(PathBuf::from);
  let opened = info("InstallSource").zip(info("PackageName"));
  let opened = opened.map(|(folder, name)| folder.join(name));
  opened.into_iter().chain(info("LocalPackage")).collect()
}

/// Whether it is a package of ours for this version that still has the files in it.
fn installs(package: &Path, version: &Version) -> bool {
  let Some(package) = package
    .is_file()
    .then(|| Database::open(package, MSIDBOPEN_READONLY))
    .flatten()
  else {
    return false;
  };
  let property = |name| package.first(&format!("SELECT `Value` FROM `Property` WHERE `Property`='{name}'"));
  let property = |name| property(name).map(|row| row.text());
  let cabinet = package.first("SELECT `Cabinet` FROM `Media`").map(|row| row.text());
  let cabinet = cabinet.as_deref().and_then(|name| name.strip_prefix('#'));
  let files = cabinet.and_then(|name| package.first(&format!("SELECT `Data` FROM `_Streams` WHERE `Name`='{name}'")));
  property("UpgradeCode").as_deref() == Some(OF_ALL_VERSIONS)
    && property("ProductVersion") == Some(version.to_string())
    && files.is_some_and(|row| row.size() > 0)
}

struct Closes(Handle);

impl Drop for Closes {
  fn drop(&mut self) {
    // SAFETY: Windows has given it to us, and nobody uses it after this.
    unsafe { MsiCloseHandle(self.0) };
  }
}

struct Database(Closes);

struct Row(Closes);

impl Database {
  fn open(file: &Path, mode: *const u16) -> Option<Self> {
    let file = wide(&file.to_string_lossy());
    let mut database = 0;
    // SAFETY: the name ends with a zero, and `mode` is one of the numbers that stand for a mode.
    let opened = unsafe { MsiOpenDatabaseW(file.as_ptr(), mode, &mut database) };
    (opened == 0).then(|| Self(Closes(database)))
  }

  fn view(&self, query: &str, given: Handle) -> Option<Closes> {
    let query = wide(query);
    let mut view = 0;
    // SAFETY: the database is open, and the query ends with a zero.
    let opened = unsafe { MsiDatabaseOpenViewW(self.0.0, query.as_ptr(), &mut view) };
    let view = (opened == 0).then(|| Closes(view))?;
    // SAFETY: the view is open, and `given` is an open record or none.
    (unsafe { MsiViewExecute(view.0, given) } == 0).then_some(view)
  }

  fn first(&self, query: &str) -> Option<Row> {
    let view = self.view(query, 0)?;
    let mut row = 0;
    // SAFETY: the view is open.
    (unsafe { MsiViewFetch(view.0, &mut row) } == 0).then(|| Row(Closes(row)))
  }
}

impl Row {
  fn text(&self) -> String {
    let mut value = [0_u16; 256];
    let mut units = value.len() as u32;
    // SAFETY: the record is open, and Windows writes no more than this many units.
    let read = unsafe { MsiRecordGetStringW(self.0.0, 1, value.as_mut_ptr(), &mut units) };
    match read {
      0 => until_zero(&value).to_string_lossy().into_owned(),
      _ => String::new(),
    }
  }

  fn size(&self) -> u32 {
    // SAFETY: the record is open.
    unsafe { MsiRecordDataSize(self.0.0, 1) }
  }
}

fn installed_product(upgrade_code: &str) -> Option<Vec<u16>> {
  let code = wide(upgrade_code);
  let mut product = vec![0_u16; 39];
  // SAFETY: the code ends with a zero, and a product code has 38 letters and a zero.
  let found = unsafe { MsiEnumRelatedProductsW(code.as_ptr(), 0, 0, product.as_mut_ptr()) };
  (found == 0).then_some(product)
}

fn product_info(product: &[u16], what: &str) -> Option<OsString> {
  let what = wide(what);
  let mut value = vec![0_u16; 32_768];
  let mut units = value.len() as u32;
  // SAFETY: both texts end with a zero, and Windows writes no more than this many units.
  let read = unsafe { MsiGetProductInfoW(product.as_ptr(), what.as_ptr(), value.as_mut_ptr(), &mut units) };
  (read == 0).then(|| until_zero(&value))
}

#[cfg(test)]
mod tests {
  use super::*;

  const MSIDBOPEN_CREATE: *const u16 = ptr::without_provenance(3);

  #[link(name = "msi", kind = "raw-dylib")]
  unsafe extern "system" {
    fn MsiCreateRecord(fields: u32) -> Handle;
    fn MsiRecordSetStreamW(record: Handle, field: u32, file: *const u16) -> u32;
    fn MsiDatabaseCommit(database: Handle) -> u32;
  }

  fn package(folder: &Path, name: &str, version: &str, has_files: bool) -> PathBuf {
    let file = folder.join(name);
    let database = Database::open(&file, MSIDBOPEN_CREATE).unwrap();
    for query in [
      "CREATE TABLE `Property` (`Property` CHAR(72) NOT NULL, `Value` CHAR(0) NOT NULL PRIMARY KEY `Property`)",
      "CREATE TABLE `Media` (`DiskId` SHORT NOT NULL, `Cabinet` CHAR(255) PRIMARY KEY `DiskId`)",
      "INSERT INTO `Media` (`DiskId`, `Cabinet`) VALUES (1, '#cab1.cab')",
      &format!("INSERT INTO `Property` (`Property`, `Value`) VALUES ('UpgradeCode', '{OF_ALL_VERSIONS}')"),
      &format!("INSERT INTO `Property` (`Property`, `Value`) VALUES ('ProductVersion', '{version}')"),
    ] {
      database.view(query, 0).expect(query);
    }
    if has_files {
      let files = folder.join("cab1.cab");
      fs::write(&files, "all files").unwrap();
      // SAFETY: the record is open and has this field, and the name ends with a zero.
      let row = unsafe {
        let row = Closes(MsiCreateRecord(1));
        assert_eq!(
          MsiRecordSetStreamW(row.0, 1, wide(&files.to_string_lossy()).as_ptr()),
          0
        );
        row
      };
      let insert = "INSERT INTO `_Streams` (`Name`, `Data`) VALUES ('cab1.cab', ?)";
      database.view(insert, row.0).unwrap();
    }
    // SAFETY: the database is open.
    assert_eq!(unsafe { MsiDatabaseCommit(database.0.0) }, 0);
    file
  }

  #[test]
  fn update_needs_a_whole_package_of_the_version_that_is_there() {
    let made = tempfile::tempdir().unwrap();
    let kept = tempfile::tempdir().unwrap();
    let make = |name: &str, version: &str, has_files| package(made.path(), name, version, has_files);
    let now = Version::new(1, 0, 1);
    let (older, stripped) = (make("older.msi", "1.0.0", true), make("stripped.msi", "1.0.1", false));
    let (whole, newer) = (make("whole.msi", "1.0.1", true), make("newer.msi", "1.0.2", true));
    let gone = made.path().join("gone.msi");
    let broken = made.path().join("broken.msi");
    fs::write(&broken, "no package").unwrap();
    let files = || {
      let all = fs::read_dir(kept.path()).unwrap().flatten();
      let mut names: Vec<_> = all.map(|file| file.file_name().into_string().unwrap()).collect();
      names.sort();
      names
    };
    // One that an earlier update has left there is no way back to this version.
    fs::copy(&older, kept.path().join("simpleharness-1.0.0-x64.msi")).unwrap();
    let useless = vec![gone, broken, older, stripped, newer];
    let refused = keeps_one_of(kept.path(), &now, || useless.clone());
    assert!(refused.unwrap_err().to_string().contains("1.0.1"));
    assert_eq!(files(), ["simpleharness-1.0.0-x64.msi"]);

    let found = useless.into_iter().chain([whole]).collect();
    keeps_one_of(kept.path(), &now, || found).unwrap();
    assert_eq!(files(), ["simpleharness-1.0.1-x64.msi"]);
    assert!(installs(&kept.path().join("simpleharness-1.0.1-x64.msi"), &now));
    keeps_one_of(kept.path(), &now, || panic!("it is there")).unwrap();
  }

  #[test]
  fn update_finds_no_package_of_a_product_that_is_not_there() {
    assert_eq!(installed_product("{00000000-0000-0000-0000-000000000001}"), None);
  }
}
