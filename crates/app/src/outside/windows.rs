use std::ffi::c_void;
use std::num::NonZeroIsize;
use std::ptr;

use lurq::app::window::WindowHandle;
use lurq::raw_window_handle::RawWindowHandle;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromRect};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
  GetForegroundWindow, IsIconic, IsWindowArranged, IsWindowVisible, SW_RESTORE, SW_SHOWNORMAL, SetForegroundWindow,
  ShowWindow,
};
use windows_sys::core::HRESULT;

use super::Strip;

/// What `ShellExecuteW` answers up to here is an error.
const LARGEST_ERROR: usize = 32;

pub fn is_on_a_screen(strip: Strip) -> bool {
  let strip = RECT {
    left: strip.left,
    top: strip.top,
    right: strip.right,
    bottom: strip.bottom,
  };
  // SAFETY: Windows only reads the rectangle, and only during the call.
  let screen = unsafe { MonitorFromRect(&raw const strip, MONITOR_DEFAULTTONULL) };
  !screen.is_null()
}

pub fn is_in_front(window: &WindowHandle) -> bool {
  let Some(window) = made(window) else { return false };
  let window = window.get() as HWND;
  // SAFETY: both only look, and answer for a window that is gone as well.
  unsafe { GetForegroundWindow() == window && IsIconic(window) == 0 }
}

pub fn to_front(window: &WindowHandle) {
  let Some(window) = made(window) else { return };
  let window = window.get() as HWND;
  // SAFETY: no pointer is handed over, and a window that is gone is an error that Windows says.
  unsafe {
    // One that is only just being made comes by itself, once it has its place.
    if IsWindowVisible(window) == 0 {
      return;
    }
    if IsIconic(window) != 0 {
      ShowWindow(window, SW_RESTORE);
    }
    SetForegroundWindow(window);
  }
}

/// With `open` Windows would start a program that has taken the place of the folder.
pub fn show_folder(folder: &str) {
  shell("explore", folder);
}

/// The default verb for JavaScript can execute the file.
pub fn edit_script(file: &str) {
  shell("edit", file);
}

fn shell(verb: &str, path: &str) {
  let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
  let (operation, path) = (wide(verb), wide(path));
  // SAFETY: both texts end with a zero and live until the call is over, and Windows only reads them.
  let answer = unsafe {
    ShellExecuteW(
      ptr::null_mut(),
      operation.as_ptr(),
      path.as_ptr(),
      ptr::null(),
      ptr::null(),
      SW_SHOWNORMAL,
    )
  };
  if answer as usize <= LARGEST_ERROR {
    tracing::warn!("Explorer cannot perform {verb}: {}", answer as usize);
  }
}

fn made(window: &WindowHandle) -> Option<NonZeroIsize> {
  match window.raw_window_handle() {
    Some(RawWindowHandle::Win32(window)) => Some(window.hwnd),
    _ => None,
  }
}

const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;

#[link(name = "dwmapi")]
unsafe extern "system" {
  fn DwmGetWindowAttribute(window: HWND, attribute: u32, value: *mut c_void, size: u32) -> HRESULT;
}

pub fn is_rounded(window: NonZeroIsize) -> bool {
  let (window, mut wish) = (window.get() as HWND, 0_u32);
  // SAFETY: Windows writes one `u32`, for which there is room, and answers for a window that is gone with an error.
  let (answer, is_beside_another) = unsafe {
    let (value, size) = ((&raw mut wish).cast(), size_of::<u32>() as u32);
    let answer = DwmGetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE, value, size);
    (answer, IsWindowArranged(window) != 0)
  };
  // Windows 10 rounds no window and does not know what is asked here.
  answer >= 0 && !is_beside_another
}
