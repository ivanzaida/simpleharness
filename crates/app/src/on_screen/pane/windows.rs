use std::ptr::{null_mut, without_provenance_mut};

use lurq::app::window::WindowHandle;
use lurq::raw_window_handle::RawWindowHandle;
use simpleharness_link::on_screen::WINDOW_PROPERTY;
use windows_sys::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
  GWL_STYLE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SetPropW,
  SetWindowLongPtrW, SetWindowPos, WS_CLIPSIBLINGS, WS_POPUP, WS_VISIBLE,
};

use crate::on_screen::desktop::{self, NORMAL_DPI, hwnd, wide};
use crate::on_screen::place::Area;

/// Explorer takes a window that is as large as a monitor for one in full screen, and puts the taskbar away.
const IS_NOT_IN_FULL_SCREEN: &str = "NonRudeHWND";

pub fn raw(handle: &WindowHandle) -> Option<i64> {
  match handle.raw_window_handle()? {
    RawWindowHandle::Win32(made) => Some(made.hwnd.get() as i64),
    _ => None,
  }
}

pub fn place(window: i64) -> Option<Area> {
  desktop::place(hwnd(window))
}

pub fn scale(window: i64) -> f32 {
  // SAFETY: a window that is gone has none.
  unsafe { GetDpiForWindow(hwnd(window)) as f32 / NORMAL_DPI }
}

pub fn moves(window: i64, wanted: Area) {
  let (width, height) = wanted.size();
  let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
  // SAFETY: the window is one of this thread, and one that is gone is an error like any other.
  unsafe {
    SetWindowPos(hwnd(window), null_mut(), wanted.left, wanted.top, width, height, flags);
  }
}

pub fn dress(window: i64) {
  let window = hwnd(window);
  let is_so = without_provenance_mut(1);
  let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_FRAMECHANGED;
  // Windows makes one that has a caption no smaller than a title bar, and winit gives it one even where none is drawn. The name
  // of a chat is lower than that.
  // SAFETY: the window is one of this thread, and the names end with a zero.
  unsafe {
    for name in [WINDOW_PROPERTY, IS_NOT_IN_FULL_SCREEN] {
      SetPropW(window, wide(name).as_ptr(), is_so);
    }
    SetWindowLongPtrW(window, GWL_STYLE, (WS_POPUP | WS_VISIBLE | WS_CLIPSIBLINGS) as isize);
    SetWindowPos(window, null_mut(), 0, 0, 0, 0, flags);
  }
}

/// Nobody gets to one that is put away here.
pub fn may_be_pressed(_: i64, _: bool) {}

/// A press beside the round ends of the sign goes to what lies there.
pub fn cut_round(window: i64, (width, height): (i32, i32)) {
  // SAFETY: Windows owns the region from here on.
  unsafe {
    // One pixel around it is kept, for there its edge is drawn half through. Those named last are not in it.
    let round = CreateRoundRectRgn(-1, -1, width + 2, height + 2, height + 2, height + 2);
    SetWindowRgn(hwnd(window), round, 1);
  }
}
