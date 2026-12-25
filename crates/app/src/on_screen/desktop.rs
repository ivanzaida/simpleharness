use std::collections::HashMap;
use std::ffi::c_void;
use std::num::NonZeroIsize;
use std::ptr::{null, null_mut};

use simpleharness_link::on_screen::{MARK, Point};
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::Graphics::Dwm::{
  DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWINDOWATTRIBUTE, DwmGetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
  EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::{
  EnumWindows, GWL_EXSTYLE, GetClassNameW, GetForegroundWindow, GetPropW, GetShellWindow, GetWindowLongPtrW,
  GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, IsZoomed, MONITORINFOF_PRIMARY,
  SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW, WS_EX_LAYERED, WS_EX_LAYOUTRTL, WS_EX_TRANSPARENT,
};
use windows_sys::core::BOOL;

use super::place::{Area, Monitor, Seen, View, far_beside};
use crate::outside::is_rounded;

pub const NORMAL_DPI: f32 = 96.0;
const TASKBARS: [&str; 2] = ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"];
/// The Start menu, the search and what else of Windows comes over the taskbar. The window of a packaged app has this class too,
/// but stands inside of another one that is in front in its place.
const START_MENU_AND_SEARCH: &str = "Windows.UI.Core.CoreWindow";

pub(super) fn hwnd(window: i64) -> HWND {
  window as isize as HWND
}

pub(super) fn wide(text: &str) -> Vec<u16> {
  text.encode_utf16().chain([0]).collect()
}

#[derive(Default)]
pub struct Desktop {
  monitors: Option<Vec<Monitor>>,
  /// What is worth no look at each step of a glide.
  slow: Slow,
}

#[derive(Clone, Default)]
struct Slow {
  in_the_way: Vec<Area>,
  start_menu_on: Option<isize>,
  filled: Vec<isize>,
  is_mirrored: bool,
}

impl Desktop {
  /// Something else in place of the real ones, for a test shows nothing on those.
  pub fn on(monitors: Option<Vec<Monitor>>) -> Self {
    Self {
      monitors,
      ..Self::default()
    }
  }

  /// Where nobody sees a window.
  pub fn beside(&self) -> Point {
    let made_up = self.monitors.iter().flatten().copied();
    let all: Vec<Area> = monitors()
      .into_iter()
      .chain(made_up)
      .map(|monitor| monitor.whole)
      .collect();
    far_beside(&all)
  }

  pub fn look(&mut self, windows: &[i64], looks_around: bool) -> View {
    let monitors = self.monitors.clone().unwrap_or_else(monitors);
    if looks_around {
      self.slow = around(windows, &monitors);
    }
    let Slow {
      in_the_way,
      start_menu_on,
      filled,
      is_mirrored,
    } = self.slow.clone();
    let windows: HashMap<i64, Seen> = windows
      .iter()
      .filter_map(|window| Some((*window, seen(hwnd(*window))?)))
      .collect();
    View {
      monitors,
      windows,
      in_the_way,
      start_menu_on,
      filled,
      is_mirrored,
    }
  }
}

fn area(rect: RECT) -> Area {
  Area {
    left: rect.left,
    top: rect.top,
    right: rect.right,
    bottom: rect.bottom,
  }
}

pub(super) fn place(window: HWND) -> Option<Area> {
  let mut rect = RECT::default();
  // SAFETY: `rect` outlives the call, and a window that is gone is an error.
  (unsafe { GetWindowRect(window, &mut rect) } != 0).then(|| area(rect))
}

fn attribute<T: Default>(window: HWND, attribute: DWMWINDOWATTRIBUTE) -> Option<T> {
  let mut value = T::default();
  // SAFETY: the value is as large as is said.
  let answer = unsafe {
    let size = size_of::<T>() as u32;
    DwmGetWindowAttribute(window, attribute as u32, (&raw mut value).cast::<c_void>(), size)
  };
  (answer >= 0).then_some(value)
}

fn is_cloaked(window: HWND) -> bool {
  attribute::<u32>(window, DWMWA_CLOAKED).is_some_and(|cloaked| cloaked != 0)
}

pub(super) fn is_seen(window: HWND) -> bool {
  // SAFETY: both only ask, and a window that is gone is neither.
  unsafe { IsWindowVisible(window) != 0 && IsIconic(window) == 0 && !is_cloaked(window) }
}

fn seen(window: HWND) -> Option<Seen> {
  // SAFETY: any number may be asked about.
  if unsafe { IsWindow(window) } == 0 {
    return None;
  }
  let framed = attribute::<RECT>(window, DWMWA_EXTENDED_FRAME_BOUNDS).filter(|rect| rect.right > rect.left);
  Some(Seen {
    place: framed.map(area).or_else(|| place(window))?,
    is_in_sight: is_seen(window),
    // SAFETY: it only asks.
    is_maximized: unsafe { IsZoomed(window) } != 0,
    is_rounded: NonZeroIsize::new(window as isize).is_some_and(is_rounded),
    process: process(window),
  })
}

pub(super) fn process(window: HWND) -> u32 {
  let mut process = 0;
  // SAFETY: `process` outlives the call, and stays 0 for a window that is gone.
  unsafe { GetWindowThreadProcessId(window, &mut process) };
  process
}

pub(super) fn class(window: HWND) -> String {
  let mut name = [0; 256];
  // SAFETY: the buffer is as long as is said, and a window that is gone has no class.
  let length = unsafe { GetClassNameW(window, name.as_mut_ptr(), name.len() as i32) };
  String::from_utf16_lossy(&name[..length.max(0) as usize])
}

pub(super) fn extended_style(window: HWND) -> u32 {
  // SAFETY: a window that is gone has none.
  unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 }
}

pub(super) fn has_our_mark(window: HWND) -> bool {
  let name = wide(MARK);
  // SAFETY: the name ends with a zero.
  !unsafe { GetPropW(window, name.as_ptr()) }.is_null()
}

pub(super) fn lets_the_pointer_through(window: HWND) -> bool {
  let both = WS_EX_LAYERED | WS_EX_TRANSPARENT;
  extended_style(window) & both == both
}

fn monitors() -> Vec<Monitor> {
  unsafe extern "system" fn each(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
    // SAFETY: this is the list below, which nobody else uses meanwhile.
    unsafe { &mut *(list as *mut Vec<HMONITOR>) }.push(monitor);
    1
  }
  let mut handles: Vec<HMONITOR> = Vec::new();
  // SAFETY: the list outlives the call.
  unsafe {
    EnumDisplayMonitors(null_mut(), null(), Some(each), &raw mut handles as LPARAM);
  }
  let mut found: Vec<(bool, Monitor)> = handles.into_iter().filter_map(monitor).collect();
  found.sort_by_key(|(is_main, _)| !is_main);
  found.into_iter().map(|(_, monitor)| monitor).collect()
}

fn monitor(handle: HMONITOR) -> Option<(bool, Monitor)> {
  let mut about = MONITORINFO {
    cbSize: size_of::<MONITORINFO>() as u32,
    ..Default::default()
  };
  let (mut dpi, mut same) = (0, 0);
  // SAFETY: all three outlive the calls, and `about` says how large it is.
  let (is_there, has_scale) = unsafe {
    (
      GetMonitorInfoW(handle, &mut about) != 0,
      GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi, &mut same) >= 0,
    )
  };
  let monitor = Monitor {
    id: handle as isize,
    whole: area(about.rcMonitor),
    work: area(about.rcWork),
    scale: if has_scale { dpi as f32 / NORMAL_DPI } else { 1.0 },
  };
  is_there.then_some((about.dwFlags & MONITORINFOF_PRIMARY != 0, monitor))
}

#[cfg(feature = "driven")]
pub fn scale_near(area: Area) -> f32 {
  let real = View {
    monitors: monitors(),
    ..View::default()
  };
  real.monitor_of(area).map_or(1.0, |monitor| monitor.scale)
}

fn all_front_first() -> Vec<HWND> {
  unsafe extern "system" fn each(window: HWND, list: LPARAM) -> BOOL {
    // SAFETY: this is the list below, which nobody else uses meanwhile.
    unsafe { &mut *(list as *mut Vec<HWND>) }.push(window);
    1
  }
  let mut windows: Vec<HWND> = Vec::new();
  // SAFETY: the list outlives the call.
  unsafe {
    EnumWindows(Some(each), &raw mut windows as LPARAM);
  }
  windows
}

fn around(used: &[i64], monitors: &[Monitor]) -> Slow {
  let ours = std::process::id();
  let mut found = Slow {
    start_menu_on: start_menu(),
    ..Slow::default()
  };
  let mut open: Vec<&Monitor> = monitors.iter().collect();
  for window in all_front_first() {
    if !is_seen(window) {
      continue;
    }
    let Some(place) = place(window) else { continue };
    if has_our_mark(window) {
      // Of two that would give way to each other, only one does.
      if process(window) < ours && !lets_the_pointer_through(window) {
        found.in_the_way.push(place);
      }
      continue;
    }
    if TASKBARS.contains(&&*class(window)) {
      found.in_the_way.push(place);
      found.is_mirrored |= extended_style(window) & WS_EX_LAYOUTRTL != 0;
      continue;
    }
    // SAFETY: it only asks.
    let is_the_desktop = window == unsafe { GetShellWindow() };
    if is_the_desktop || lets_the_pointer_through(window) {
      continue;
    }
    let is_used = used.contains(&(window as i64));
    open.retain(|monitor| {
      let is_filled = !is_used && place.holds(monitor.whole);
      if is_filled {
        found.filled.push(monitor.id);
      }
      let is_covered = is_used && place.common(monitor.whole).is_some();
      !is_filled && !is_covered
    });
  }
  found
}

fn start_menu() -> Option<isize> {
  // SAFETY: both only ask, and there is always a nearest monitor.
  unsafe {
    let front = GetForegroundWindow();
    let is_open = class(front) == START_MENU_AND_SEARCH && !is_cloaked(front);
    is_open.then(|| MonitorFromWindow(front, MONITOR_DEFAULTTONEAREST) as isize)
  }
}

/// With the animations of Windows off.
pub fn is_still() -> bool {
  let mut moves: BOOL = 1;
  // SAFETY: Windows writes one number.
  let asked = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut moves).cast(), 0) };
  asked != 0 && moves == 0
}

/// In milliseconds since Windows was started, over which it begins again after 49 days.
pub fn last_input() -> u32 {
  #[repr(C)]
  struct LastInput {
    size: u32,
    time: u32,
  }
  // windows-sys has it only with a feature, for which everything that is built on it would have to be built anew.
  #[link(name = "user32")]
  unsafe extern "system" {
    fn GetLastInputInfo(last: *mut LastInput) -> BOOL;
  }
  let mut last = LastInput {
    size: size_of::<LastInput>() as u32,
    time: 0,
  };
  // SAFETY: `last` outlives the call and says how large it is.
  unsafe { GetLastInputInfo(&mut last) };
  last.time
}
