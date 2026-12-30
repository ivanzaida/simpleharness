use std::ffi::c_void;
use std::num::NonZeroIsize;
use std::ptr::{null, null_mut};

use simpleharness_link::on_screen::{Point, WINDOW_PROPERTY};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::{
  DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWINDOWATTRIBUTE, DwmGetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
  EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows_sys::Win32::UI::HiDpi::{
  DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
  EnumWindows, GWL_EXSTYLE, GetClassNameW, GetCursorPos, GetForegroundWindow, GetPropW, GetShellWindow,
  GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, IsZoomed,
  MONITORINFOF_PRIMARY, SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW, WS_EX_LAYERED, WS_EX_LAYOUTRTL,
  WS_EX_TRANSPARENT,
};
use windows_sys::core::BOOL;

use super::Around;
use crate::on_screen::place::{Area, Monitor, Seen, far_beside};
use crate::outside::is_rounded;

pub const NORMAL_DPI: f32 = 96.0;
const TASKBARS: [&str; 2] = ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"];
/// The window of a packaged app has this class too, but stands inside of another one that is in front in its place.
const START_MENU_AND_SEARCH: &str = "Windows.UI.Core.CoreWindow";

pub fn begin() {
  // lurq does the same, but only once it runs, and until then Windows would tell of other pixels.
  // SAFETY: it only changes how Windows counts for this program.
  unsafe {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
  }
}

pub fn hwnd(window: i64) -> HWND {
  window as isize as HWND
}

pub fn wide(text: &str) -> Vec<u16> {
  text.encode_utf16().chain([0]).collect()
}

/// Far away from every monitor. A hidden window would draw only once it is seen, and be empty for a moment.
pub fn beside(monitors: &[Monitor]) -> Point {
  let all: Vec<Area> = monitors.iter().map(|monitor| monitor.whole).collect();
  far_beside(&all)
}

fn area(rect: RECT) -> Area {
  Area {
    left: rect.left,
    top: rect.top,
    right: rect.right,
    bottom: rect.bottom,
  }
}

pub(in crate::on_screen) fn place(window: HWND) -> Option<Area> {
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

pub(in crate::on_screen) fn is_seen(window: HWND) -> bool {
  // SAFETY: both only ask, and a window that is gone is neither.
  unsafe { IsWindowVisible(window) != 0 && IsIconic(window) == 0 && !is_cloaked(window) }
}

pub fn seen(window: i64) -> Option<Seen> {
  let window = hwnd(window);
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

pub(in crate::on_screen) fn process(window: HWND) -> u32 {
  let mut process = 0;
  // SAFETY: `process` outlives the call, and stays 0 for a window that is gone.
  unsafe { GetWindowThreadProcessId(window, &mut process) };
  process
}

pub(in crate::on_screen) fn class(window: HWND) -> String {
  let mut name = [0; 256];
  // SAFETY: the buffer is as long as is said, and a window that is gone has no class.
  let length = unsafe { GetClassNameW(window, name.as_mut_ptr(), name.len() as i32) };
  String::from_utf16_lossy(&name[..length.max(0) as usize])
}

pub(in crate::on_screen) fn extended_style(window: HWND) -> u32 {
  // SAFETY: a window that is gone has none.
  unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 }
}

pub(in crate::on_screen) fn has_our_mark(window: HWND) -> bool {
  let name = wide(WINDOW_PROPERTY);
  // SAFETY: the name ends with a zero.
  !unsafe { GetPropW(window, name.as_ptr()) }.is_null()
}

pub(in crate::on_screen) fn lets_the_pointer_through(window: HWND) -> bool {
  let both = WS_EX_LAYERED | WS_EX_TRANSPARENT;
  extended_style(window) & both == both
}

pub fn monitors() -> Vec<Monitor> {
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

pub fn around(used: &[i64], monitors: &[Monitor]) -> Around {
  let ours = std::process::id();
  let mut found = Around {
    start_menu_on: start_menu(),
    ..Around::default()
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
        found.signs_give_way_to.push(place);
      }
      continue;
    }
    if TASKBARS.contains(&&*class(window)) {
      found.signs_give_way_to.push(place);
      found.are_notices_at_the_left |= extended_style(window) & WS_EX_LAYOUTRTL != 0;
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
        found.filled_by_others.push(monitor.id);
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

pub fn has_no_animations() -> bool {
  let mut moves: BOOL = 1;
  // SAFETY: Windows writes one number.
  let asked = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut moves).cast(), 0) };
  asked != 0 && moves == 0
}

/// In milliseconds, which begin again at 0 after 49 days.
pub fn last_input() -> u32 {
  let mut last = LASTINPUTINFO {
    cbSize: size_of::<LASTINPUTINFO>() as u32,
    dwTime: 0,
  };
  // SAFETY: `last` outlives the call and says how large it is.
  let _ = unsafe { GetLastInputInfo(&mut last) };
  last.dwTime
}

pub fn pointer() -> Option<Point> {
  let mut at = POINT::default();
  // SAFETY: `at` outlives the call.
  (unsafe { GetCursorPos(&mut at) } != 0).then_some(Point { x: at.x, y: at.y })
}
