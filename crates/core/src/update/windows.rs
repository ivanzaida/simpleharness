use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, ExitCode, Stdio};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use shipmap_sdk::{MsiUi, PlatformAdapter, VerifiedArtifact, WindowsMsiAdapter};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE, MAX_PATH, WAIT_OBJECT_0};
use windows::Win32::System::Diagnostics::ToolHelp::{
  CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use windows::Win32::System::Threading::{
  GetExitCodeProcess, INFINITE, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
  PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW, WaitForSingleObject,
};
use windows::core::{PWSTR, w};

use super::Installer;
use super::record::{LOG, Record};
use crate::process::let_children_outlive_this_program;

/// The first argument of the runner's program when it only waits for the installer.
pub const AFTER_UPDATE: &str = "--after-update";

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// It stands in `installer/simpleharness.wxs` and never changes.
const OF_ALL_VERSIONS: &str = "{3A8420CB-17A3-41CE-B0F2-24213AAB8A2E}";
const WINDOW: &str = "simpleharness.exe";
const WAITS: &str = "simpleharness-after-update.exe";
const PREVIOUS: &str = "previous";
const PATIENCE: Duration = Duration::from_secs(30);
const PAUSE: Duration = Duration::from_millis(100);
/// It is done, and Windows wants to be restarted or restarts itself.
const DONE: [u32; 3] = [0, 3010, 1641];
const UNKNOWN: u32 = u32::MAX;

pub fn installer() -> Option<Arc<dyn Installer>> {
  let folder = env::current_exe().ok()?.parent()?.canonicalize().ok()?;
  let installed = installed_in()?.canonicalize().ok()?;
  (folder == installed).then(|| Arc::new(Msi { folder }) as Arc<dyn Installer>)
}

pub fn sweep(folder: &Path) {
  let _ = fs::remove_file(folder.join(WAITS));
}

struct Msi {
  folder: PathBuf,
}

impl Installer for Msi {
  fn installs(&self, package: &VerifiedArtifact, folder: &Path) -> Result<(), Told> {
    // The SDK finds the installer of Windows by this variable.
    if !is_folder_of_windows(env::var_os("SystemRoot")) {
      return Err(told!("update.other_windows"));
    }
    if let Err(error) = keep_previous(folder) {
      tracing::warn!(%error, "the package of the version that is there now is not kept");
    }
    self.until_all_have_ended()?;
    let failed = |error: io::Error| told!("update.not_started", why = &error);
    let_children_outlive_this_program().map_err(failed)?;
    // Before the installer, for without it nobody would open the window after one that fails.
    let mut waits = Waits::start(folder, &self.window()).map_err(failed)?;
    let installer = WindowsMsiAdapter {
      ui: MsiUi::Passive,
      log_path: folder.join(LOG),
    };
    let started = installer.install(package);
    started.map_err(|error| told!("update.not_started", why = error.to_string()))?;
    let ours = std::process::id();
    let running = processes().map_err(failed)?;
    let number = running
      .iter()
      .find(|process| process.parent == ours && process.name.eq_ignore_ascii_case("msiexec.exe"))
      .map(|process| process.number);
    // While this is open, Windows gives the number to nobody else.
    let _open = number.and_then(|number| open(number).ok());
    waits.for_program(number.unwrap_or(0));
    Ok(())
  }

  fn opens_window(&self) -> io::Result<()> {
    let_children_outlive_this_program()?;
    open_window(&self.window())
  }
}

impl Msi {
  fn window(&self) -> PathBuf {
    self.folder.join(WINDOW)
  }

  fn until_all_have_ended(&self) -> Result<(), Told> {
    let begun = Instant::now();
    loop {
      let there = programs_in(&self.folder);
      if there.is_empty() {
        return Ok(());
      }
      if begun.elapsed() > PATIENCE {
        return Err(told!("update.still_runs", programs = there.join(", ")));
      }
      thread::sleep(PAUSE);
    }
  }
}

struct Waits {
  input: ChildStdin,
  says: mpsc::Receiver<()>,
}

impl Waits {
  /// It is a copy, for the installer replaces the program that it is a copy of.
  fn start(folder: &Path, window: &Path) -> io::Result<Self> {
    let program = folder.join(WAITS);
    fs::copy(env::current_exe()?, &program)?;
    let mut child = Command::new(program)
      .arg(AFTER_UPDATE)
      .args([folder, window])
      .current_dir(folder)
      .stdin(Stdio::piped())
      .stdout(Stdio::piped())
      .stderr(Stdio::null())
      .creation_flags(CREATE_NO_WINDOW)
      .spawn()?;
    let (input, output) = (child.stdin.take(), child.stdout.take());
    let (Some(input), Some(output)) = (input, output) else {
      return Err(io::ErrorKind::BrokenPipe.into());
    };
    let (tell, says) = mpsc::channel();
    thread::spawn(move || {
      for _ in BufReader::new(output).lines().map_while(Result::ok) {
        let _ = tell.send(());
      }
    });
    let waits = Self { input, says };
    waits.hears()?;
    Ok(waits)
  }

  fn hears(&self) -> io::Result<()> {
    let heard = self.says.recv_timeout(PATIENCE);
    heard.map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "nobody waits for its end"))
  }

  fn for_program(&mut self, number: u32) {
    let told = writeln!(self.input, "{number}").and_then(|()| self.hears());
    if let Err(error) = told {
      tracing::error!(%error, "the window may not open again if the installer fails");
    }
  }
}

/// `given` is the folder of the updates and the window to open if nothing was installed. If all is well, the installer opens it.
pub fn after_update(mut given: impl Iterator<Item = OsString>) -> ExitCode {
  let (Some(folder), Some(window)) = (given.next(), given.next()) else {
    return ExitCode::from(2);
  };
  println!("ready");
  let mut number = String::new();
  let _ = io::stdin().read_line(&mut number);
  let installer = number.trim().parse().ok().and_then(|number| open(number).ok());
  println!("waits");
  let code = installer.and_then(|installer| ends(&installer)).unwrap_or(UNKNOWN);
  if DONE.contains(&code) {
    return ExitCode::SUCCESS;
  }
  // If it cannot be written, the window still says that nothing was installed.
  let _ = Record::ended_with(Path::new(&folder), code);
  match open_window(Path::new(&window)) {
    Ok(()) => ExitCode::SUCCESS,
    Err(_) => ExitCode::FAILURE,
  }
}

fn open_window(window: &Path) -> io::Result<()> {
  let mut command = Command::new(window);
  if let Some(folder) = window.parent() {
    command.current_dir(folder);
  }
  let nothing = Stdio::null;
  command.stdin(nothing()).stdout(nothing()).stderr(nothing());
  command.spawn().map(drop)
}

fn open(process: u32) -> io::Result<OwnedHandle> {
  let rights = PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION;
  // SAFETY: what it gives is ours to close.
  unsafe {
    let handle = OpenProcess(rights, false, process)?;
    Ok(OwnedHandle::from_raw_handle(handle.0))
  }
}

fn ends(process: &OwnedHandle) -> Option<u32> {
  let process = HANDLE(process.as_raw_handle());
  let mut code = 0;
  // SAFETY: the handle is open for as long as `process` is there.
  unsafe {
    let has_ended = WaitForSingleObject(process, INFINITE) == WAIT_OBJECT_0;
    (has_ended && GetExitCodeProcess(process, &mut code).is_ok()).then_some(code)
  }
}

struct Process {
  number: u32,
  parent: u32,
  name: String,
}

fn processes() -> io::Result<Vec<Process>> {
  let mut entry = PROCESSENTRY32W {
    dwSize: size_of::<PROCESSENTRY32W>() as u32,
    ..Default::default()
  };
  let mut all = Vec::new();
  // SAFETY: `entry` says how large it is, and the list is closed when `_list` goes.
  unsafe {
    let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
    let _list = OwnedHandle::from_raw_handle(list.0);
    let mut next = Process32FirstW(list, &mut entry);
    while next.is_ok() {
      all.push(Process {
        number: entry.th32ProcessID,
        parent: entry.th32ParentProcessID,
        name: until_zero(&entry.szExeFile).to_string_lossy().into_owned(),
      });
      next = Process32NextW(list, &mut entry);
    }
  }
  Ok(all)
}

/// Without this one. What belongs to somebody else cannot be asked, and does not run from the folder of this person.
fn programs_in(folder: &Path) -> Vec<String> {
  let is_there = |process: &Process| {
    let file = open(process.number).ok().and_then(|process| file_of(&process));
    let its = file.and_then(|file| file.parent()?.canonicalize().ok());
    process.number != std::process::id() && its.is_some_and(|its| its == folder)
  };
  let all = processes().unwrap_or_default();
  all.into_iter().filter(is_there).map(|process| process.name).collect()
}

fn file_of(process: &OwnedHandle) -> Option<PathBuf> {
  const LONGEST: usize = 32_768;
  let mut name = vec![0_u16; LONGEST];
  let mut units = LONGEST as u32;
  let process = HANDLE(process.as_raw_handle());
  // SAFETY: the handle is open, and Windows writes no more than this many units.
  let read = unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut units) };
  read.ok()?;
  Some(OsString::from_wide(&name[..units as usize]).into())
}

fn installed_in() -> Option<PathBuf> {
  let mut value = vec![0_u16; 32_768];
  let mut bytes = (value.len() * 2) as u32;
  // SAFETY: both texts end with a zero, and Windows writes no more than this many bytes.
  let read = unsafe {
    RegGetValueW(
      HKEY_CURRENT_USER,
      w!(r"Software\simpleharness\Installer"),
      w!("Folder"),
      RRF_RT_REG_SZ,
      None,
      Some(value.as_mut_ptr().cast()),
      Some(&mut bytes),
    )
  };
  (read == ERROR_SUCCESS).then(|| until_zero(&value).into())
}

fn is_folder_of_windows(said: Option<OsString>) -> bool {
  let mut folder = [0_u16; MAX_PATH as usize];
  // SAFETY: Windows writes no more than the length of `folder`.
  let units = unsafe { GetSystemWindowsDirectoryW(Some(&mut folder)) };
  let folder = until_zero(&folder);
  let is_same = |said: OsString| {
    said
      .to_string_lossy()
      .trim_end_matches('\\')
      .eq_ignore_ascii_case(&folder.to_string_lossy())
  };
  units != 0 && said.is_some_and(is_same)
}

#[link(name = "msi", kind = "raw-dylib")]
unsafe extern "system" {
  fn MsiEnumRelatedProductsW(upgrade_code: *const u16, reserved: u32, index: u32, product: *mut u16) -> u32;
  fn MsiGetProductInfoW(product: *const u16, what: *const u16, value: *mut u16, units: *mut u32) -> u32;
}

/// Windows has the package of what is installed under a name of its own, and removes it with the version.
fn keep_previous(folder: &Path) -> io::Result<()> {
  let not_there = || io::Error::from(io::ErrorKind::NotFound);
  let product = installed_product(OF_ALL_VERSIONS).ok_or_else(not_there)?;
  let package = product_info(&product, "LocalPackage").ok_or_else(not_there)?;
  let folder = folder.join(PREVIOUS);
  fs::create_dir_all(&folder)?;
  let name = format!("simpleharness-{}-x64.msi", env!("CARGO_PKG_VERSION"));
  let new = folder.join("new.msi");
  fs::copy(package, &new)?;
  for old in fs::read_dir(&folder)?.flatten() {
    if old.path() != new {
      fs::remove_file(old.path())?;
    }
  }
  fs::rename(new, folder.join(name))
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

fn until_zero(units: &[u16]) -> OsString {
  let end = units.iter().position(|unit| *unit == 0).unwrap_or(units.len());
  OsString::from_wide(&units[..end])
}

fn wide(text: &str) -> Vec<u16> {
  OsString::from(text).encode_wide().chain([0]).collect()
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn update_knows_each_program_of_its_folder() {
    let mut running = Command::new(env::current_exe().unwrap())
      .args([
        "--exact",
        "update::system::tests::update_helper_that_waits",
        "--ignored",
      ])
      .stdin(Stdio::piped())
      .stdout(Stdio::null())
      .creation_flags(CREATE_NO_WINDOW)
      .spawn()
      .unwrap();
    let there = env::current_exe().unwrap().parent().unwrap().canonicalize().unwrap();
    let name = env::current_exe()
      .unwrap()
      .file_name()
      .unwrap()
      .to_string_lossy()
      .into_owned();
    assert!(programs_in(&there).contains(&name));
    drop(running.stdin.take());
    assert!(running.wait().unwrap().success());
    assert!(programs_in(&tempfile::tempdir().unwrap().path().canonicalize().unwrap()).is_empty());
  }

  #[test]
  #[ignore = "started by another test"]
  fn update_helper_that_waits() {
    let _ = io::stdin().read_line(&mut String::new());
  }

  #[test]
  fn update_takes_the_installer_only_from_the_folder_of_windows() {
    let own = env::var_os("SystemRoot").unwrap();
    assert!(is_folder_of_windows(Some(own.clone())));
    let mut ends_so = own;
    ends_so.push("\\");
    assert!(is_folder_of_windows(Some(ends_so)));
    assert!(!is_folder_of_windows(Some(r"D:\Windows".into())));
    assert!(!is_folder_of_windows(None));
  }

  #[test]
  fn update_hears_how_the_installer_ends() {
    let mut child = Command::new("cmd")
      .args(["/c", "exit", "1603"])
      .creation_flags(CREATE_NO_WINDOW)
      .spawn()
      .unwrap();
    let installer = open(child.id()).unwrap();
    assert_eq!(ends(&installer), Some(1603));
    child.wait().unwrap();
  }

  #[test]
  fn update_finds_no_package_of_a_product_that_is_not_there() {
    assert_eq!(installed_product("{00000000-0000-0000-0000-000000000001}"), None);
  }
}
