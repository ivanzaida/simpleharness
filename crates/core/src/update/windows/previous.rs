use std::collections::HashMap;
use std::ffi::{OsString, c_void};
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr;

use semver::Version;

use super::super::record::{PREVIOUS, name_of_package};
use super::{until_zero, wide};

type Handle = u32;

/// Without one of them the version would not start.
const PROGRAMS: [&str; 4] = [
  "simpleharness.exe",
  "simpleharness-runner.exe",
  "simpleharness-pdf.exe",
  "simpleharness-hands.exe",
];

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
  fn MsiRecordGetInteger(record: Handle, field: u32) -> i32;
  fn MsiRecordReadStream(record: Handle, field: u32, into: *mut u8, bytes: *mut u32) -> u32;
  fn MsiRecordGetStringW(record: Handle, field: u32, value: *mut u16, units: *mut u32) -> u32;
  fn MsiCloseHandle(handle: Handle) -> u32;
}

pub fn keeps(folder: &Path, programs: &Path) -> io::Result<()> {
  let version = Version::parse(env!("CARGO_PKG_VERSION")).map_err(io::Error::other)?;
  keeps_one_of(&folder.join(PREVIOUS), &version, programs, packages_of_windows)
}

fn keeps_one_of(
  folder: &Path,
  version: &Version,
  programs: &Path,
  others: impl FnOnce() -> Vec<PathBuf>,
) -> io::Result<()> {
  fs::create_dir_all(folder)?;
  let kept = folder.join(name_of_package(version));
  let brings_back = |package: &Path| {
    let into = tempfile::tempdir_in(folder)?;
    brings_back(package, version, programs, into.path())
  };
  let is_whole = |package: &Path| match brings_back(package) {
    Ok(()) => true,
    Err(error) => {
      tracing::info!(%error, package = %package.display(), "a package is no way back");
      false
    }
  };
  if !is_whole(&kept) {
    let new = folder.join("new.msi");
    let copies = |package: &PathBuf| fs::copy(package, &new).is_ok() && is_whole(&new);
    if !others().iter().any(copies) {
      let _ = fs::remove_file(&new);
      let why = format!("no whole package of version {version} is left on this computer");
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

/// Unpacks all that is in it. Nobody has signed what the person has opened or Windows has kept, so the programs that run now are the
/// measure: it has to have the very same ones.
fn brings_back(package: &Path, version: &Version, programs: &Path, into: &Path) -> io::Result<()> {
  let not = |why: &str| io::Error::new(io::ErrorKind::InvalidData, why.to_owned());
  if !package.is_file() {
    return Err(io::ErrorKind::NotFound.into());
  }
  let database = Database::open(package, MSIDBOPEN_READONLY).ok_or_else(|| not("it is no package"))?;
  let property = |name| {
    let row = database.first(&format!("SELECT `Value` FROM `Property` WHERE `Property`='{name}'"));
    row.map(|row| row.text(1))
  };
  if property("UpgradeCode").as_deref() != Some(OF_ALL_VERSIONS) {
    return Err(not("it is of another program"));
  }
  if property("ProductVersion") != Some(version.to_string()) {
    return Err(not("it is of another version"));
  }
  let cabinet = database.first("SELECT `Cabinet` FROM `Media`").map(|row| row.text(1));
  let name = cabinet.as_deref().and_then(|name| name.strip_prefix('#'));
  let name = name.ok_or_else(|| not("its files are somewhere else"))?;
  let packed = database.first(&format!("SELECT `Data` FROM `_Streams` WHERE `Name`='{name}'"));
  let cabinet = into.join("all.cab");
  packed.ok_or_else(|| not("its files are gone"))?.writes(1, &cabinet)?;
  let unpacked = unpacks(&cabinet, into)?;
  let mut brought = HashMap::new();
  for row in database.all("SELECT `File`, `FileName`, `FileSize` FROM `File`") {
    let (key, name) = (row.text(1), row.text(2));
    let file = unpacked.get(&key).ok_or_else(|| not("a file is missing in it"))?;
    if fs::metadata(file)?.len() != u64::from(row.number(3)) {
      return Err(not("a file in it has another size"));
    }
    // Before the bar stands its name of eight letters.
    let long = name.rsplit('|').next().unwrap_or(&name).to_owned();
    brought.insert(long, file);
  }
  for program in PROGRAMS {
    let file = brought.get(program).ok_or_else(|| not("a program is missing in it"))?;
    if fs::read(file)? != fs::read(programs.join(program))? {
      return Err(not("a program in it is another one than the one that is there"));
    }
  }
  Ok(())
}

const SPFILENOTIFY_FILEINCABINET: u32 = 0x11;
const SPFILENOTIFY_NEEDNEWCABINET: u32 = 0x12;
const SPFILENOTIFY_FILEEXTRACTED: u32 = 0x13;
const FILEOP_DOIT: u32 = 1;
const FILEOP_ABORT: u32 = 0;
const NO_ERROR: u32 = 0;
const ERROR_FILE_NOT_FOUND: u32 = 2;

#[repr(C)]
struct FileInCabinet {
  name: *const u16,
  size: u32,
  error: u32,
  date: u16,
  time: u16,
  attributes: u16,
  target: [u16; 260],
}

#[repr(C)]
struct FilePaths {
  target: *const u16,
  source: *const u16,
  error: u32,
  flags: u32,
}

#[link(name = "setupapi", kind = "raw-dylib")]
unsafe extern "system" {
  fn SetupIterateCabinetW(
    cabinet: *const u16,
    reserved: u32,
    tell: unsafe extern "system" fn(*mut c_void, u32, usize, usize) -> u32,
    context: *mut c_void,
  ) -> i32;
}

struct Unpacking<'a> {
  into: &'a Path,
  files: HashMap<String, PathBuf>,
}

/// By the names that they have in it. Where they come to lie is not said by the cabinet.
fn unpacks(cabinet: &Path, into: &Path) -> io::Result<HashMap<String, PathBuf>> {
  let mut unpacking = Unpacking {
    into,
    files: HashMap::new(),
  };
  let cabinet = wide_path(cabinet);
  // SAFETY: the name ends with a zero, and `unpacking` lives until the call is over, which is when nobody is told any more.
  let is_done = unsafe { SetupIterateCabinetW(cabinet.as_ptr(), 0, is_told, (&raw mut unpacking).cast()) };
  match is_done {
    0 => Err(io::Error::last_os_error()),
    _ => Ok(unpacking.files),
  }
}

unsafe extern "system" fn is_told(context: *mut c_void, what: u32, one: usize, _: usize) -> u32 {
  match what {
    SPFILENOTIFY_FILEINCABINET => {
      // SAFETY: `context` is what `unpacks` has given and nobody else has it now, and Windows says that `one` is such a file, whose
      // name ends with a zero.
      let (unpacking, file) = unsafe { (&mut *context.cast::<Unpacking>(), &mut *(one as *mut FileInCabinet)) };
      // SAFETY: as above.
      let name = unsafe { text_at(file.name) };
      let target = unpacking.into.join(unpacking.files.len().to_string());
      let units = wide_path(&target);
      let Some(room) = file.target.get_mut(..units.len()) else {
        return FILEOP_ABORT;
      };
      room.copy_from_slice(&units);
      unpacking.files.insert(name, target);
      FILEOP_DOIT
    }
    // SAFETY: Windows says that `one` is such a pair of paths.
    SPFILENOTIFY_FILEEXTRACTED => unsafe { (*(one as *const FilePaths)).error },
    SPFILENOTIFY_NEEDNEWCABINET => ERROR_FILE_NOT_FOUND,
    _ => NO_ERROR,
  }
}

/// # Safety
///
/// It has to end with a zero.
unsafe fn text_at(units: *const u16) -> String {
  // SAFETY: nothing behind the zero is read.
  let units = unsafe {
    let length = (0..).take_while(|at| *units.add(*at) != 0).count();
    std::slice::from_raw_parts(units, length)
  };
  String::from_utf16_lossy(units)
}

fn wide_path(path: &Path) -> Vec<u16> {
  path.as_os_str().encode_wide().chain([0]).collect()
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
    let file = wide_path(file);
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
    self.all(query).next()
  }

  fn all(&self, query: &str) -> impl Iterator<Item = Row> + use<> {
    let view = self.view(query, 0);
    std::iter::from_fn(move || {
      let mut row = 0;
      // SAFETY: the view is open.
      (unsafe { MsiViewFetch(view.as_ref()?.0, &mut row) } == 0).then(|| Row(Closes(row)))
    })
  }
}

impl Row {
  fn text(&self, field: u32) -> String {
    let mut value = [0_u16; 256];
    let mut units = value.len() as u32;
    // SAFETY: the record is open, and Windows writes no more than this many units.
    let read = unsafe { MsiRecordGetStringW(self.0.0, field, value.as_mut_ptr(), &mut units) };
    match read {
      0 => until_zero(&value).to_string_lossy().into_owned(),
      _ => String::new(),
    }
  }

  fn number(&self, field: u32) -> u32 {
    // SAFETY: the record is open.
    unsafe { MsiRecordGetInteger(self.0.0, field) }.cast_unsigned()
  }

  fn writes(&self, field: u32, to: &Path) -> io::Result<()> {
    let mut file = File::create(to)?;
    let mut piece = vec![0; 64 * 1024];
    loop {
      let mut bytes = piece.len() as u32;
      // SAFETY: the record is open, and Windows writes no more than this many bytes.
      let read = unsafe { MsiRecordReadStream(self.0.0, field, piece.as_mut_ptr(), &mut bytes) };
      if read != 0 {
        return Err(io::Error::from_raw_os_error(read.cast_signed()));
      }
      if bytes == 0 {
        return Ok(());
      }
      file.write_all(&piece[..bytes as usize])?;
    }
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
  use std::os::windows::process::CommandExt;
  use std::process::Command;

  use super::super::CREATE_NO_WINDOW;
  use super::*;

  const MSIDBOPEN_CREATE: *const u16 = ptr::without_provenance(3);

  #[link(name = "msi", kind = "raw-dylib")]
  unsafe extern "system" {
    fn MsiCreateRecord(fields: u32) -> Handle;
    fn MsiRecordSetStreamW(record: Handle, field: u32, file: *const u16) -> u32;
    fn MsiDatabaseCommit(database: Handle) -> u32;
  }

  struct Made<'a> {
    version: &'a str,
    /// The name in the cabinet, the name on the disk and what is in it.
    files: Vec<(&'a str, &'a str, String)>,
    is_packed: bool,
    lists_files: bool,
    says_size: Option<usize>,
  }

  impl Made<'_> {
    fn whole() -> Self {
      let keys = ["Window", "Runner", "Pdf", "Hands"];
      let files = keys.into_iter().zip(PROGRAMS);
      Self {
        version: "1.0.1",
        files: files
          .map(|(key, name)| (key, name, format!("{name} of 1.0.1")))
          .collect(),
        is_packed: true,
        lists_files: true,
        says_size: None,
      }
    }

    fn cabinet(&self, folder: &Path) -> PathBuf {
      let cabinet = folder.join("cab1.cab");
      if !self.is_packed {
        fs::write(&cabinet, "all files").unwrap();
        return cabinet;
      }
      let mut says = [
        ".Set CabinetNameTemplate=cab1.cab",
        ".Set DiskDirectoryTemplate=.",
        ".Set CompressionType=LZX",
      ]
      .join("\n");
      for (key, _, held) in &self.files {
        fs::write(folder.join(key), held).unwrap();
        says += &format!("\n{key} {key}");
      }
      fs::write(folder.join("cab.ddf"), says).unwrap();
      let made = Command::new("makecab")
        .args(["/F", "cab.ddf"])
        .current_dir(folder)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .unwrap();
      assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stdout));
      cabinet
    }

    fn package(&self, to: &Path) -> PathBuf {
      let folder = tempfile::tempdir().unwrap();
      let database = Database::open(to, MSIDBOPEN_CREATE).unwrap();
      let does = |query: &str| drop(database.view(query, 0).expect(query));
      does("CREATE TABLE `Property` (`Property` CHAR(72) NOT NULL, `Value` CHAR(0) NOT NULL PRIMARY KEY `Property`)");
      does("CREATE TABLE `Media` (`DiskId` SHORT NOT NULL, `Cabinet` CHAR(255) PRIMARY KEY `DiskId`)");
      does("INSERT INTO `Media` (`DiskId`, `Cabinet`) VALUES (1, '#cab1.cab')");
      for (name, value) in [("UpgradeCode", OF_ALL_VERSIONS), ("ProductVersion", self.version)] {
        does(&format!(
          "INSERT INTO `Property` (`Property`, `Value`) VALUES ('{name}', '{value}')"
        ));
      }
      if self.lists_files {
        does(
          "CREATE TABLE `File` (`File` CHAR(72) NOT NULL, `FileName` CHAR(255) NOT NULL, `FileSize` LONG NOT NULL PRIMARY KEY \
           `File`)",
        );
        for (key, name, held) in &self.files {
          let size = self.says_size.unwrap_or(held.len());
          does(&format!(
            "INSERT INTO `File` (`File`, `FileName`, `FileSize`) VALUES ('{key}', 'SHORT~1.EXE|{name}', {size})"
          ));
        }
      }
      // SAFETY: the record is open and has this field, and the name ends with a zero.
      let row = unsafe {
        let row = Closes(MsiCreateRecord(1));
        let cabinet = wide_path(&self.cabinet(folder.path()));
        assert_eq!(MsiRecordSetStreamW(row.0, 1, cabinet.as_ptr()), 0);
        row
      };
      let insert = "INSERT INTO `_Streams` (`Name`, `Data`) VALUES ('cab1.cab', ?)";
      database.view(insert, row.0).unwrap();
      // SAFETY: the database is open.
      assert_eq!(unsafe { MsiDatabaseCommit(database.0.0) }, 0);
      to.to_owned()
    }
  }

  #[test]
  fn update_needs_a_package_that_brings_back_the_programs_that_are_there() {
    let folder = tempfile::tempdir().unwrap();
    let at = |name: &str| folder.path().join(name);
    let (kept, programs) = (at("kept"), at("programs"));
    let now = Version::new(1, 0, 1);
    fs::create_dir_all(&kept).unwrap();
    fs::create_dir_all(&programs).unwrap();
    for (_, name, held) in Made::whole().files {
      fs::write(programs.join(name), held).unwrap();
    }
    let changed = |name: &str, change: &dyn Fn(&mut Made)| {
      let mut made = Made::whole();
      change(&mut made);
      made.package(&at(name))
    };
    let broken = at("broken.msi");
    fs::write(&broken, "no package").unwrap();
    let useless = [
      ("no such file", at("gone.msi")),
      ("no package", broken),
      ("older", changed("older.msi", &|made| made.version = "1.0.0")),
      ("newer", changed("newer.msi", &|made| made.version = "1.0.2")),
      ("no cabinet", changed("no-cabinet.msi", &|made| made.is_packed = false)),
      ("no list", changed("no-list.msi", &|made| made.lists_files = false)),
      (
        "neither",
        changed("neither.msi", &|made| {
          (made.is_packed, made.lists_files) = (false, false)
        }),
      ),
      ("three", changed("three.msi", &|made| drop(made.files.pop()))),
      ("other size", changed("size.msi", &|made| made.says_size = Some(3))),
      (
        "other build",
        changed("build.msi", &|made| made.files[1].2 = "another".into()),
      ),
    ];
    let files = || {
      let all = fs::read_dir(&kept).unwrap().flatten();
      let names = all.map(|file| file.file_name().into_string().unwrap());
      names.collect::<Vec<_>>()
    };
    // One that an earlier update has left there is no way back to this version.
    let left = "simpleharness-1.0.0-x64.msi";
    Made::whole().package(&kept.join(left));
    for (what, package) in &useless {
      let refused = keeps_one_of(&kept, &now, &programs, || vec![package.clone()]);
      assert!(refused.unwrap_err().to_string().contains("1.0.1"), "{what}");
      assert_eq!(files(), [left], "{what}");
    }

    let whole = Made::whole().package(&at("whole.msi"));
    let found = useless.into_iter().map(|(_, package)| package).chain([whole]);
    keeps_one_of(&kept, &now, &programs, || found.collect()).unwrap();
    assert_eq!(files(), ["simpleharness-1.0.1-x64.msi"]);
    keeps_one_of(&kept, &now, &programs, || panic!("it is there")).unwrap();
  }

  #[test]
  fn update_finds_no_package_of_a_product_that_is_not_there() {
    assert_eq!(installed_product("{00000000-0000-0000-0000-000000000001}"), None);
  }
}
