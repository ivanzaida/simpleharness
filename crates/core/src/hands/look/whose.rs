use std::env;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, HWND, LPARAM};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::Storage::Packaging::Appx::{
  GetApplicationUserModelId, GetPackageFullName, GetPackagePathByFullName,
};
use windows::Win32::System::StationsAndDesktops::{GetThreadDesktop, GetUserObjectInformationW, UOI_NAME};
use windows::Win32::System::Threading::{
  GetCurrentThreadId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::WindowsAndMessaging::{
  EnumChildWindows, EnumThreadWindows, EnumWindows, InternalGetWindowText, WINDOW_EX_STYLE, WINDOW_STYLE, WS_CAPTION,
  WS_EX_CONTROLPARENT, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{BOOL, HSTRING, PWSTR};

use super::super::window::{
  self, MOST_OWNERS, area, class, extended_style, keyboard_in, owners_from_the_nearest, place_in_sight, process_of,
  root, thread_of,
};
use super::super::{App, Handle, Program, Window};
use super::tree::common;
use crate::tools::path::plain;

const NORMAL_DPI: f32 = 96.0;
/// Packaged apps draw inside a window of this program, which is none of theirs.
const FRAMES: &str = "ApplicationFrameHost.exe";
const FRAME: &str = "applicationframewindow";
const INSIDE_A_FRAME: &str = "windows.ui.core.corewindow";
/// Explorer has the desktop and the taskbar as well.
const FOLDER: &str = "cabinetwclass";
/// They have an app ID like any packaged app: the Start menu, the search, the lock screen and questions about passwords.
const FOLDERS_OF_WINDOWS_ITSELF: [&str; 3] = ["SystemApps", "ShellExperiences", "ShellComponents"];
const SHELL: &str = "ShellHost.exe";
/// The dialog of packaged apps in which a file is chosen. It is a program of its own, and its window belongs to theirs.
const PICKER: &str = "PickerHost.exe";
/// Draws the pages inside other apps. Their lists drop down in windows of this program.
const PAGES: &str = "msedgewebview2.exe";
const FOLDER_OF_PAGES: &str = r"Microsoft\EdgeWebView\Application";
const MENU: &str = "#32768";
const DROPPED_LIST: &str = "combolbox";
const TOOLTIP: &str = "tooltips_class32";
const USUAL_DESKTOP: &str = "Default";

pub fn windows_folder() -> PathBuf {
  env::var_os("SystemRoot").map_or_else(|| r"C:\Windows".into(), PathBuf::from)
}

pub fn is_same(one: &Program, other: &Program) -> bool {
  match (one, other) {
    (Program::File(one), Program::File(other)) => same_text(one, other),
    (Program::AppId(one), Program::AppId(other)) => same_text(one, other),
    _ => false,
  }
}

fn same_text(one: &str, other: &str) -> bool {
  one == other || one.to_lowercase() == other.to_lowercase()
}

/// As Windows spells it, so that the same file has one name.
pub fn real_path(path: &Path) -> String {
  path.canonicalize().map_or_else(|_| plain(path), |path| plain(&path))
}

pub struct Running {
  pub program: Program,
  /// Of a packaged app too.
  pub file: String,
}

pub fn app_if_usable(window: Handle) -> Option<Running> {
  let mut window = root(window)?;
  for _ in 0..MOST_OWNERS {
    let found = program_of(process_of(window))?;
    let file = Path::new(&found.file);
    let (folder, name) = (file.parent()?, file.file_name()?.to_str()?);
    let system = windows_folder().join("System32");
    let is_of_system = |other: &str| name.eq_ignore_ascii_case(other) && same_text(&plain(folder), &plain(&system));
    if is_of_system(PICKER) || name.eq_ignore_ascii_case(PAGES) && is_installed_in(FOLDER_OF_PAGES, folder) {
      window = root(*owners_from_the_nearest(window).first()?)?;
      continue;
    }
    if is_of_system(FRAMES) {
      return framed(window);
    }
    if is_explorer(&found.file) {
      return is_of_a_folder(window).then_some(found);
    }
    return (!is_of_system(SHELL) && !is_part_of_windows(file)).then_some(found);
  }
  None
}

pub fn is_of(app: &App, window: Handle) -> bool {
  app_if_usable(window).is_some_and(|found| is_same(&found.program, &app.program))
}

pub fn explorer() -> String {
  real_path(&windows_folder().join("explorer.exe"))
}

fn is_explorer(file: &str) -> bool {
  Path::new(file)
    .file_name()
    .is_some_and(|name| name.eq_ignore_ascii_case("explorer.exe"))
    && same_text(file, &explorer())
}

/// Where only an administrator can put a program.
fn is_installed_in(part: &str, folder: &Path) -> bool {
  let folder = folder.to_string_lossy().to_lowercase();
  ["ProgramFiles", "ProgramFiles(x86)"].iter().any(|variable| {
    env::var(variable).is_ok_and(|programs| {
      let part = Path::new(&programs.to_lowercase()).join(part.to_lowercase());
      Path::new(&folder).starts_with(part)
    })
  })
}

pub fn is_part_of_windows(file: &Path) -> bool {
  let windows = plain(&windows_folder()).to_lowercase();
  FOLDERS_OF_WINDOWS_ITSELF.iter().any(|part| {
    let part = Path::new(&windows).join(part.to_lowercase());
    Path::new(&file.to_string_lossy().to_lowercase()).starts_with(part)
  })
}

fn framed(window: Handle) -> Option<Running> {
  if class(window) != FRAME {
    return None;
  }
  let frame = process_of(window);
  let mut inside = inside(window);
  inside.retain(|inside| class(*inside) == INSIDE_A_FRAME && process_of(*inside) != frame);
  if let Some(inside) = inside.first() {
    return program_of(process_of(*inside));
  }
  // While it is minimized, the app is not in its frame. What is asked here stands at the frame itself, and only the program
  // that owns it can have written it there.
  // SAFETY: a window that is gone is an error like any other.
  let id = unsafe {
    let store: IPropertyStore = SHGetPropertyStoreForWindow(window.into()).ok()?;
    store.GetValue(&PKEY_AppUserModel_ID).ok()?.to_string()
  };
  id.contains('!').then(|| Running {
    program: Program::AppId(id),
    file: String::new(),
  })
}

fn inside(window: Handle) -> Vec<Handle> {
  all(|each, list| {
    // SAFETY: the list outlives the call.
    unsafe {
      let _ = EnumChildWindows(Some(window.into()), Some(each), list);
    }
  })
}

pub fn has_inside(window: Handle, name: &str) -> bool {
  inside(window).into_iter().any(|inside| class(inside) == name)
}

fn is_of_a_folder(window: Handle) -> bool {
  let owners = owners_from_the_nearest(window);
  if [window].iter().chain(&owners).any(|window| class(*window) == FOLDER) {
    return true;
  }
  // Each folder has a thread of its own, and so its menus are told from those of the desktop and the taskbar.
  let beside = all(|each, list| {
    // SAFETY: the list outlives the call.
    unsafe {
      let _ = EnumThreadWindows(thread_of(window), Some(each), list);
    }
  });
  beside.into_iter().any(|window| class(window) == FOLDER)
}

fn program_of(process: u32) -> Option<Running> {
  // SAFETY: the buffers are as long as is said, and the handle is closed after its last use.
  unsafe {
    let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
    let mut length = 32_768;
    let mut path = vec![0; length as usize];
    let found = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length);
    let id = text(|length, text| GetApplicationUserModelId(handle, length, text) == ERROR_SUCCESS);
    let package = text(|length, text| GetPackageFullName(handle, length, text) == ERROR_SUCCESS);
    let _ = CloseHandle(handle);
    found.ok()?;
    let file = real_path(Path::new(&String::from_utf16_lossy(&path[..length as usize])));
    // What a packaged app starts gets its ID as well. A terminal must not hide behind it.
    let is_its_own = package.and_then(|name| package_folder(&name)).is_some_and(|folder| {
      let folder = real_path(Path::new(&folder)).to_lowercase();
      Path::new(&file.to_lowercase()).starts_with(folder)
    });
    let program = match id {
      Some(id) if is_its_own => Program::AppId(id),
      _ => Program::File(file.clone()),
    };
    Some(Running { program, file })
  }
}

pub fn package_folder(package: &str) -> Option<String> {
  let name = HSTRING::from(package);
  // SAFETY: the name ends with a zero.
  text(|length, text| unsafe { GetPackagePathByFullName(&name, length, text) } == ERROR_SUCCESS)
}

/// Windows writes the text and its length with the zero at the end.
fn text(ask: impl Fn(&mut u32, Option<PWSTR>) -> bool) -> Option<String> {
  let mut length = 1024;
  let mut text = vec![0; length as usize];
  let is_there = ask(&mut length, Some(PWSTR(text.as_mut_ptr())));
  is_there.then(|| String::from_utf16_lossy(&text[..(length as usize).saturating_sub(1)]))
}

pub fn is_dropped_list(window: Handle) -> bool {
  class(window) == DROPPED_LIST
}

type Each = unsafe extern "system" fn(HWND, LPARAM) -> BOOL;

fn all(ask: impl FnOnce(Each, LPARAM)) -> Vec<Handle> {
  unsafe extern "system" fn each(window: HWND, list: LPARAM) -> BOOL {
    // SAFETY: this is the list below, which nobody else uses meanwhile.
    unsafe { &mut *(list.0 as *mut Vec<Handle>) }.push(window.into());
    true.into()
  }
  let mut windows = Vec::new();
  ask(each, LPARAM(&raw mut windows as isize));
  windows
}

fn on_the_screen() -> Vec<Handle> {
  let mut windows = all(|each, list| {
    // SAFETY: the list outlives the call.
    unsafe {
      let _ = EnumWindows(Some(each), list);
    }
  });
  windows.retain(|window| can_be_seen(*window) && !window::shows_an_agent(*window));
  windows
}

fn can_be_seen(window: Handle) -> bool {
  let place = place_in_sight(window);
  let has_a_place = window::is_minimized(window) || place.width > 1 && place.height > 1;
  window::is_visible(window) && !window::is_cloaked(window) && has_a_place
}

fn has_caption(window: Handle) -> bool {
  WINDOW_STYLE(window::style(window)).contains(WS_CAPTION)
}

fn click_goes_through(window: Handle) -> bool {
  extended_style(window).contains(WS_EX_LAYERED | WS_EX_TRANSPARENT)
}

pub fn running_front_first() -> Vec<Running> {
  let mut found: Vec<Running> = Vec::new();
  for window in on_the_screen()
    .into_iter()
    .filter(|window| !click_goes_through(*window))
  {
    let new = app_if_usable(window).filter(|new| !found.iter().any(|known| is_same(&known.program, &new.program)));
    found.extend(new);
  }
  found
}

/// What is attached to another window comes last, for a look at that one has it too.
pub fn windows(app: &App) -> Vec<Window> {
  let front = window::front();
  let mut found = on_the_screen();
  found.retain(|window| !click_goes_through(*window) && is_of(app, *window));
  let attached: Vec<Handle> = found.iter().flat_map(|window| popups_front_first(*window)).collect();
  found.sort_by_key(|window| (attached.contains(window), Some(*window) != front));
  found.into_iter().map(|handle| window(handle, app)).collect()
}

pub fn window_of(app: &App, handle: Handle) -> Option<Window> {
  let is_there =
    can_be_seen(handle) && !window::shows_an_agent(handle) && !click_goes_through(handle) && is_of(app, handle);
  is_there.then(|| window(handle, app))
}

pub fn window(handle: Handle, app: &App) -> Window {
  Window {
    handle,
    app: app.clone(),
    title: title(handle),
    place: place_in_sight(handle),
    scale: scale_of_its_monitor(handle),
    minimized: window::is_minimized(handle),
  }
}

/// Unlike `GetWindowText` it asks no window, not even one of our own.
pub fn title(window: Handle) -> String {
  let mut title = [0; 512];
  // SAFETY: a window that is gone has none.
  let length = unsafe { InternalGetWindowText(window.into(), &mut title) };
  String::from_utf16_lossy(&title[..length.max(0) as usize])
}

/// An app that knows nothing of small pixels draws its window smaller, and Windows enlarges it afterwards.
pub fn drawn_scale(window: Handle) -> f32 {
  // SAFETY: a window that is gone has none.
  let dpi = unsafe { GetDpiForWindow(window.into()) };
  match dpi {
    0 => 1.0,
    dpi => dpi as f32 / NORMAL_DPI / scale_of_its_monitor(window),
  }
}

pub fn scale_of_its_monitor(window: Handle) -> f32 {
  let (mut dpi, mut same) = (0, 0);
  // SAFETY: both values outlive the call.
  let asked = unsafe {
    let monitor = MonitorFromWindow(window.into(), MONITOR_DEFAULTTONEAREST);
    GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same)
  };
  if asked.is_ok() { dpi as f32 / NORMAL_DPI } else { 1.0 }
}

pub fn is_on_the_usual_desktop() -> bool {
  let mut name = [0u16; 32];
  // SAFETY: the buffer is as long as is said.
  let asked = unsafe {
    GetThreadDesktop(GetCurrentThreadId()).and_then(|desktop| {
      let size = size_of_val(&name) as u32;
      GetUserObjectInformationW(HANDLE(desktop.0), UOI_NAME, Some(name.as_mut_ptr().cast()), size, None)
    })
  };
  // One with a longer name is another one.
  asked.is_ok()
    && String::from_utf16_lossy(&name)
      .trim_end_matches('\0')
      .eq_ignore_ascii_case(USUAL_DESKTOP)
}

pub fn is_all_on_the_screen(window: Handle) -> bool {
  let mut monitor = MONITORINFO {
    cbSize: size_of::<MONITORINFO>() as u32,
    ..Default::default()
  };
  // SAFETY: `monitor` outlives the call and says how large it is.
  let is_known = unsafe {
    let nearest = MonitorFromWindow(window.into(), MONITOR_DEFAULTTONEAREST);
    GetMonitorInfoW(nearest, &mut monitor).as_bool()
  };
  let place = place_in_sight(window);
  is_known && common(place, area(monitor.rcMonitor)) == Some(place)
}

/// Any program can attach one to the window of another: ask whose it is.
pub fn popups_front_first(window: Handle) -> Vec<Handle> {
  let mut found = on_the_screen();
  let process = process_of(window);
  found.retain(|popup| *popup != window && !has_caption(*popup) && is_attached(*popup, window, process));
  found
}

fn is_attached(popup: Handle, window: Handle, process: u32) -> bool {
  let owners = owners_from_the_nearest(popup);
  if !owners.is_empty() {
    // One of a dialog belongs to that, and not to the window behind it as well.
    let nearest = owners.iter().find(|owner| **owner == window || has_caption(**owner));
    return nearest == Some(&window);
  }
  let class = class(popup);
  let extra = extended_style(popup);
  // A Windows Forms drop-down can have neither an owner nor a tool window style. Its shadow is a separate window.
  let is_forms_menu = class.starts_with("windowsforms10.")
    && extra.contains(WS_EX_CONTROLPARENT | WS_EX_TOPMOST)
    && WINDOW_STYLE(window::style(popup)).contains(WS_POPUP);
  let is_like_one = [MENU, DROPPED_LIST, TOOLTIP].contains(&&*class)
    || extra & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != WINDOW_EX_STYLE(0)
    || is_forms_menu;
  is_like_one
    && process_of(popup) == process
    && thread_of(popup) == thread_of(window)
    && person_works_in(thread_of(window)).is_none_or(|used| used == window)
}

fn person_works_in(thread: u32) -> Option<Handle> {
  let keyboard = keyboard_in(thread).map(|keyboard| [keyboard.menu, keyboard.focus, keyboard.active]);
  let known = keyboard
    .into_iter()
    .flatten()
    .flatten()
    .filter_map(root)
    .find(|window| has_caption(*window));
  known.or_else(|| {
    let mut windows = on_the_screen().into_iter();
    windows.find(|window| thread_of(*window) == thread && has_caption(*window))
  })
}

/// They need not be of the same app.
pub fn dialogs_before(window: Handle) -> Vec<Handle> {
  let mut found = on_the_screen();
  found.retain(|other| *other != window && has_caption(*other) && owners_from_the_nearest(*other).contains(&window));
  found
}
