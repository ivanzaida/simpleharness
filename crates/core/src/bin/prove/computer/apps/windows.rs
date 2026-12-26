//! What a window shows and its title are the person's, so nothing here asks for them. Only Explorer is asked for its folders,
//! to tell the windows of a task from theirs, and none of these is said to anybody.

use std::ffi::c_void;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::SystemTime;

use simpleharness_core::hands::{Handle, Program};
use windows::Win32::Foundation::{ERROR_SUCCESS, FILETIME, HANDLE, HWND, LPARAM, RECT, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::{
  CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoAllowSetForegroundWindow, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::System::Threading::{
  GetProcessId, GetProcessTimes, OpenProcess, PROCESS_ACCESS_RIGHTS, PROCESS_NAME_WIN32,
  PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, QueryFullProcessImageNameW,
  TerminateProcess, WaitForSingleObject,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::{
  AO_NONE, ApplicationActivationManager, Folder2, IApplicationActivationManager, IShellFolderViewDual, IShellWindows,
  IVirtualDesktopManager, IWebBrowserApp, ShellWindows, VirtualDesktopManager,
};
use windows::Win32::UI::WindowsAndMessaging::{
  EnumWindows, GetClassNameW, GetWindowRect, GetWindowThreadProcessId, HWND_TOP, IsWindowVisible, PostMessageW,
  SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SetWindowPos, ShowWindow, WM_CLOSE,
};
use windows::core::{BOOL, HSTRING, Interface, PWSTR, Result};

/// Between 1601, where Windows begins to count, and 1970, in units of 100 nanoseconds.
const FROM_1601_TO_1970: u128 = 116_444_736_000_000_000;
const LONGEST: usize = 32 * 1024;

pub fn of(program: &Program) -> Vec<Handle> {
  in_an_apartment(|| {
    let mut found: Vec<HWND> = Vec::new();
    // SAFETY: `found` outlives the call, and only `collect` uses it meanwhile.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut found as isize)) };
    let its = found.into_iter().filter(|window| is_of(*window, program));
    its.map(Handle::from).collect()
  })
}

unsafe extern "system" fn collect(window: HWND, found: LPARAM) -> BOOL {
  // SAFETY: it is the list that `of` has given.
  let found = unsafe { &mut *(found.0 as *mut Vec<HWND>) };
  found.push(window);
  true.into()
}

fn is_of(window: HWND, program: &Program) -> bool {
  // SAFETY: it takes any handle, also one of a window that is gone by now.
  if !unsafe { IsWindowVisible(window) }.as_bool() {
    return false;
  }
  let is_its = match program {
    Program::File(file) => {
      // The desktop and the taskbar are windows of Explorer too, and are always there.
      let is_ours = !file.to_lowercase().ends_with(r"\explorer.exe") || class(window) == "CabinetWClass";
      is_ours && file_of(window).is_some_and(|other| other.to_lowercase() == file.to_lowercase())
    }
    Program::AppId(id) => app_id(window).is_some_and(|other| other.eq_ignore_ascii_case(id)),
  };
  is_its && !is_hidden(window)
}

/// A packaged app that rests keeps a window that nobody sees. One on another virtual desktop is hidden in the same way, and
/// that one is open.
fn is_hidden(window: HWND) -> bool {
  let (mut cloaked, place) = (0_u32, place(window.into()));
  // SAFETY: `cloaked` has the size that is given and lives until the call is over.
  unsafe {
    let size = size_of_val(&cloaked) as u32;
    let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size);
    let is_elsewhere = || {
      let desktops: IVirtualDesktopManager = CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL)?;
      Ok::<_, windows::core::Error>(!desktops.IsWindowOnCurrentVirtualDesktop(window)?.as_bool())
    };
    let is_empty = place.left >= place.right || place.top >= place.bottom;
    is_empty || cloaked != 0 && !is_elsewhere().unwrap_or(false)
  }
}

fn class(window: HWND) -> String {
  let mut name = [0; 256];
  // SAFETY: it writes no more than the length that it is given.
  let length = unsafe { GetClassNameW(window, &mut name) };
  String::from_utf16_lossy(&name[..length as usize])
}

fn process_id(window: HWND) -> u32 {
  let mut id = 0;
  // SAFETY: `id` lives until the call is over.
  unsafe { GetWindowThreadProcessId(window, Some(&mut id)) };
  id
}

fn process_of(window: HWND) -> Option<Process> {
  Process::open(process_id(window), PROCESS_QUERY_LIMITED_INFORMATION)
}

fn file_of(window: HWND) -> Option<String> {
  let process = process_of(window)?;
  let (mut file, mut length) = (vec![0; LONGEST], LONGEST as u32);
  // SAFETY: `file` has the length that is given.
  unsafe {
    QueryFullProcessImageNameW(
      process.handle(),
      PROCESS_NAME_WIN32,
      PWSTR(file.as_mut_ptr()),
      &mut length,
    )
  }
  .ok()?;
  Some(String::from_utf16_lossy(&file[..length as usize]))
}

fn app_id(window: HWND) -> Option<String> {
  // The frame around such an app belongs to a program of Windows.
  if class(window) == "ApplicationFrameWindow" {
    // SAFETY: COM is there, see `of`.
    let store = unsafe { SHGetPropertyStoreForWindow::<IPropertyStore>(window) }.ok()?;
    // SAFETY: as above.
    let id = unsafe { store.GetValue(&PKEY_AppUserModel_ID) }.ok()?;
    return Some(id.to_string());
  }
  let process = process_of(window)?;
  let (mut id, mut length) = (vec![0; 1024], 1024);
  // SAFETY: `id` has the length that is given.
  let done = unsafe { GetApplicationUserModelId(process.handle(), &mut length, Some(PWSTR(id.as_mut_ptr()))) };
  // The length counts the zero at the end.
  (done == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&id[..length as usize - 1]))
}

/// Explorer has each tab in its list, with the window that the tab is in.
pub fn that_show(folder: &Path) -> Vec<Handle> {
  in_an_apartment(|| {
    // SAFETY: COM is there, and all that is made of it here is gone before the end.
    unsafe {
      let Ok(tabs) = CoCreateInstance::<_, IShellWindows>(&ShellWindows, None, CLSCTX_ALL) else {
        return Vec::new();
      };
      let window = |number: i32| -> Result<Option<Handle>> {
        let tab: IWebBrowserApp = tabs.Item(&VARIANT::from(number))?.cast()?;
        let view: IShellFolderViewDual = tab.Document()?.cast()?;
        let shown: Folder2 = view.Folder()?.cast()?;
        let shown = shown.Self_()?.Path()?.to_string();
        Ok(is_inside(&shown, folder).then_some(Handle(tab.HWND()?.0)))
      };
      // One that closes meanwhile, or shows no folder, only fails.
      let numbers = 0..tabs.Count().unwrap_or(0);
      numbers.filter_map(|number| window(number).ok().flatten()).collect()
    }
  })
}

fn is_inside(shown: &str, folder: &Path) -> bool {
  let folder = folder.to_string_lossy().to_lowercase();
  Path::new(&shown.to_lowercase()).starts_with(folder)
}

pub fn close(window: Handle) {
  // SAFETY: a window that is gone by now only makes it fail.
  let _ = unsafe { PostMessageW(Some(window.into()), WM_CLOSE, WPARAM(0), LPARAM(0)) };
}

/// All zero if it is gone.
pub fn place(window: Handle) -> RECT {
  let mut place = RECT::default();
  // SAFETY: `place` lives until the call is over.
  let _ = unsafe { GetWindowRect(window.into(), &mut place) };
  place
}

pub fn cover(front: Handle, behind: Handle) -> Result<()> {
  const MARGIN: i32 = 24;
  let place = place(behind);
  // SAFETY: a window that is gone by now only makes them fail.
  unsafe {
    // One that fills the screen could be neither moved nor sized.
    let _ = ShowWindow(front.into(), SW_SHOWNOACTIVATE);
    let (width, height) = (place.right - place.left, place.bottom - place.top);
    let (x, y) = (place.left - MARGIN, place.top - MARGIN);
    let (width, height) = (width + 2 * MARGIN, height + 2 * MARGIN);
    SetWindowPos(front.into(), Some(HWND_TOP), x, y, width, height, SWP_NOACTIVATE)
  }
}

pub struct Process(OwnedHandle);

impl Process {
  fn open(id: u32, rights: PROCESS_ACCESS_RIGHTS) -> Option<Self> {
    // SAFETY: the handle is a new one and nobody else has it.
    unsafe {
      OpenProcess(rights, false, id)
        .ok()
        .map(|handle| Self(OwnedHandle::from_raw_handle(handle.0)))
    }
  }

  fn handle(&self) -> HANDLE {
    HANDLE(self.0.as_raw_handle())
  }

  fn begun_since(id: u32, since: SystemTime) -> Option<Self> {
    let process = Self::open(
      id,
      PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE,
    )?;
    let [mut began, mut ended, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: all four live until the call is over.
    unsafe { GetProcessTimes(process.handle(), &mut began, &mut ended, &mut kernel, &mut user) }.ok()?;
    let began = u128::from(began.dwHighDateTime) << 32 | u128::from(began.dwLowDateTime);
    let since = since.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_nanos() / 100 + FROM_1601_TO_1970;
    (began >= since).then_some(process)
  }

  pub fn has(&self, window: Handle) -> bool {
    // SAFETY: the handle is open as long as `self` is there.
    process_id(window.into()) == unsafe { GetProcessId(self.handle()) }
  }

  pub fn has_ended(&self) -> bool {
    // SAFETY: the handle is open as long as `self` is there.
    unsafe { WaitForSingleObject(self.handle(), 0) == WAIT_OBJECT_0 }
  }

  pub fn end(&self) {
    // SAFETY: the handle is open as long as `self` is there.
    let _ = unsafe { TerminateProcess(self.handle(), 1) };
  }
}

/// `None` if the app ran already, for then the process is the person's.
pub fn activate(id: &str, arguments: &str) -> Result<Option<Process>> {
  let since = SystemTime::now();
  let (id, arguments) = (HSTRING::from(id), HSTRING::from(arguments));
  let process = in_an_apartment(move || {
    // SAFETY: COM is there, and both texts outlive the call.
    unsafe {
      let apps: IApplicationActivationManager = CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_ALL)?;
      // Without it the app would open behind the others. Then it only blinks in the taskbar, and that is no reason to fail.
      let _ = CoAllowSetForegroundWindow(&apps, None);
      apps.ActivateApplication(&id, &arguments, AO_NONE)
    }
  })?;
  Ok(Process::begun_since(process, since))
}

pub fn installed(program: &str) -> Option<PathBuf> {
  let key = HSTRING::from(format!(
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{program}"
  ));
  [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
    .into_iter()
    .filter_map(|root| text_in(root, &key))
    .map(|path| PathBuf::from(path.trim_matches('"')))
    .find(|path| path.is_file())
}

fn text_in(root: HKEY, key: &HSTRING) -> Option<String> {
  let mut text = vec![0_u16; LONGEST];
  let mut size = size_of_val(&*text) as u32;
  let into: *mut c_void = text.as_mut_ptr().cast();
  // SAFETY: `text` has the size that is given.
  let done = unsafe { RegGetValueW(root, key, None, RRF_RT_REG_SZ, None, Some(into), Some(&mut size)) };
  let length = (size as usize / 2).saturating_sub(1); // the zero at the end counts
  (done == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&text[..length]))
}

/// COM belongs to a thread, and those of tokio are not ours to set up.
fn in_an_apartment<T: Send>(work: impl FnOnce() -> T + Send) -> T {
  thread::scope(|scope| {
    let done = scope.spawn(|| {
      // SAFETY: what `work` holds of COM is gone before the end, for only its value leaves here.
      unsafe {
        let begun = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let value = work();
        if begun.is_ok() {
          CoUninitialize();
        }
        value
      }
    });
    done.join().expect("nothing in there panics")
  })
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn prove_computer_finds_no_window_of_a_program_that_does_not_run() {
    assert_eq!(of(&Program::File(r"C:\Windows\no such app.exe".into())), []);
    assert_eq!(of(&Program::AppId("Contoso.Notes_8wekyb3d8bbwe!App".into())), []);
    assert_eq!(installed("no such app.exe"), None);
  }

  #[test]
  fn prove_computer_tells_a_folder_of_the_task_from_one_of_the_person() {
    let trial = Path::new(r"C:\Users\Ada\Temp\simpleharness-prove-aB3");
    for of_the_task in [
      r"C:\Users\Ada\Temp\simpleharness-prove-aB3",
      r"C:\Users\Ada\Temp\simpleharness-prove-aB3\files\harbour",
      r"c:\users\ada\temp\Simpleharness-Prove-ab3\files\harbour\Pictures",
    ] {
      assert!(is_inside(of_the_task, trial), "{of_the_task}");
    }
    for of_the_person in [
      "",
      r"C:\Users\Ada\Temp",
      r"C:\Users\Ada\Temp\simpleharness-prove-aB34\files",
      r"D:\files\harbour",
      "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}",
    ] {
      assert!(!is_inside(of_the_person, trial), "{of_the_person}");
    }
  }
}
