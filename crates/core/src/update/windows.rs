use std::env;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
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
  PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
};
use windows::core::{PWSTR, w};

use super::Installer;
use super::record::Ended;
use crate::process::let_children_outlive_this_program;

pub const PLATFORM: &str = "windows";
pub const PACKAGE: &str = "msi";
pub const PACKAGE_ENDS: &str = "-x64.msi";

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const WINDOW: &str = "simpleharness.exe";
const COURIER: &str = "simpleharness-courier.exe";
/// Nobody has a window of it that could be closed. The next window starts it again.
const REMOTE: &str = "simpleharness-remote.exe";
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

struct Msi {
  folder: PathBuf,
}

impl Installer for Msi {
  fn program(&self) -> io::Result<PathBuf> {
    env::current_exe()
  }

  fn program_beside(&self, folder: &Path) -> io::Result<PathBuf> {
    let program = folder.join(COURIER);
    fs::copy(env::current_exe()?, &program)?;
    Ok(program)
  }

  fn prepares(&self) -> Result<(), Told> {
    // The SDK finds the installer of Windows by this variable.
    match is_folder_of_windows(env::var_os("SystemRoot")) {
      true => Ok(()),
      false => Err(told!("update.other_windows")),
    }
  }

  fn lets_go(&self) -> Result<(), Told> {
    let begun = Instant::now();
    end_in(&self.folder, REMOTE);
    loop {
      let there = programs_in(&self.folder);
      if there.is_empty() {
        break;
      }
      if begun.elapsed() > PATIENCE {
        return Err(told!("update.still_runs", programs = there.join(", ")));
      }
      thread::sleep(PAUSE);
    }
    let_children_outlive_this_program().map_err(|error| told!("update.not_started", why = &error))
  }

  fn window(&self) -> PathBuf {
    self.folder.join(WINDOW)
  }

  fn opens_window(&self) -> io::Result<()> {
    let_children_outlive_this_program()?;
    opens(&self.window())
  }
}

pub fn shows_no_window(command: &mut Command) {
  command.creation_flags(CREATE_NO_WINDOW);
}

pub struct Running(OwnedHandle);

impl Running {
  pub fn ends_within(&self, patience: Duration) -> bool {
    ends(&self.0, patience).is_some()
  }
}

pub fn running(number: u32) -> io::Result<Running> {
  open(number).map(Running)
}

/// The installer knows where the app is, and opens it.
pub fn installs(package: &VerifiedArtifact, log: &Path, _: &Path) -> Ended {
  let installer = WindowsMsiAdapter {
    ui: MsiUi::Passive,
    log_path: log.to_owned(),
  };
  if let Err(error) = installer.install(package) {
    return Ended::NotBegun(told!("update.not_started", why = error.to_string()));
  }
  let ours = std::process::id();
  let is_it = |process: &Process| process.parent == ours && process.name.eq_ignore_ascii_case("msiexec.exe");
  let number = processes().unwrap_or_default().into_iter().find(is_it);
  let installer = number.and_then(|process| open(process.number).ok());
  match installer.and_then(|installer| ends(&installer, Duration::MAX)) {
    Some(code) if DONE.contains(&code) => Ended::Well,
    code => Ended::With(code.unwrap_or(UNKNOWN)),
  }
}

pub fn opens(window: &Path) -> io::Result<()> {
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

fn ends(process: &OwnedHandle, patience: Duration) -> Option<u32> {
  let patience = u32::try_from(patience.as_millis()).unwrap_or(INFINITE);
  let process = HANDLE(process.as_raw_handle());
  let mut code = 0;
  // SAFETY: the handle is open for as long as `process` is there.
  unsafe {
    let has_ended = WaitForSingleObject(process, patience) == WAIT_OBJECT_0;
    (has_ended && GetExitCodeProcess(process, &mut code).is_ok()).then_some(code)
  }
}

pub(crate) struct Process {
  pub number: u32,
  parent: u32,
  pub name: String,
}

pub(crate) fn processes() -> io::Result<Vec<Process>> {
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
  running_in(folder).into_iter().map(|process| process.name).collect()
}

fn running_in(folder: &Path) -> Vec<Process> {
  let is_there = |process: &Process| {
    let file = open(process.number).ok().and_then(|process| file_of(&process));
    let its = file.and_then(|file| file.parent()?.canonicalize().ok());
    process.number != std::process::id() && its.is_some_and(|its| its == folder)
  };
  let all = processes().unwrap_or_default();
  all.into_iter().filter(is_there).collect()
}

fn end_in(folder: &Path, program: &str) {
  let running = running_in(folder).into_iter();
  for process in running.filter(|process| process.name.eq_ignore_ascii_case(program)) {
    // SAFETY: the handle is ours to close, and is open until then.
    let ended = unsafe {
      OpenProcess(PROCESS_TERMINATE, false, process.number).and_then(|handle| {
        let _handle = OwnedHandle::from_raw_handle(handle.0);
        TerminateProcess(handle, 0)
      })
    };
    if let Err(error) = ended {
      tracing::warn!(%error, program, "it does not end");
    }
  }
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

fn until_zero(units: &[u16]) -> OsString {
  let end = units.iter().position(|unit| *unit == 0).unwrap_or(units.len());
  OsString::from_wide(&units[..end])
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
  fn update_ends_the_connection_to_the_relay_only_in_its_own_folder() {
    let [own, other] = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    let started = |folder: &Path| {
      let program = folder.join(REMOTE);
      fs::copy(env::current_exe().unwrap(), &program).unwrap();
      let mut waits = Command::new(program);
      waits.args([
        "--exact",
        "update::system::tests::update_helper_that_waits",
        "--ignored",
      ]);
      waits.stdin(Stdio::piped()).stdout(Stdio::null());
      waits.creation_flags(CREATE_NO_WINDOW).spawn().unwrap()
    };
    let (mut ends, mut stays) = (started(own.path()), started(other.path()));
    end_in(&own.path().canonicalize().unwrap(), REMOTE);
    ends.wait().unwrap();
    assert!(stays.try_wait().unwrap().is_none());
    drop(stays.stdin.take());
    stays.wait().unwrap();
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
    assert_eq!(ends(&installer, PATIENCE), Some(1603));
    child.wait().unwrap();
  }
}
