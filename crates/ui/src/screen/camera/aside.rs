use std::num::NonZeroIsize;
use std::ptr;

use lurq::raw_window_handle::{
  DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, Win32WindowHandle, WindowHandle,
};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{
  CreateWindowExW, DestroyWindow, SW_SHOWNOACTIVATE, ShowWindow, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows_sys::core::w;

/// Nobody sees it, and it never has the focus.
pub struct Aside(HWND);

const PAST_EVERY_SCREEN: i32 = 30_000;

impl Aside {
  pub fn hidden() -> Self {
    Self::new(0, 0, (16, 16))
  }

  /// To Windows it can be seen, for only then a page of the browser is drawn.
  pub fn past_every_screen((width, height): (u32, u32)) -> Self {
    let size = (width.cast_signed(), height.cast_signed());
    let window = Self::new(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, PAST_EVERY_SCREEN, size);
    // SAFETY: it was just made.
    unsafe { ShowWindow(window.0, SW_SHOWNOACTIVATE) };
    window
  }

  fn new(style: u32, at: i32, (width, height): (i32, i32)) -> Self {
    // SAFETY: the class is one that Windows has itself, and all that may be missing is.
    let window = unsafe {
      CreateWindowExW(
        style,
        w!("STATIC"),
        w!("picture"),
        WS_POPUP,
        at,
        at,
        width,
        height,
        ptr::null_mut(),
        ptr::null_mut(),
        ptr::null_mut(),
        ptr::null(),
      )
    };
    assert!(!window.is_null(), "Windows gives no window");
    Self(window)
  }
}

impl HasWindowHandle for Aside {
  fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
    let window = NonZeroIsize::new(self.0 as isize).ok_or(HandleError::Unavailable)?;
    // SAFETY: the window is there for as long as this is.
    Ok(unsafe { WindowHandle::borrow_raw(Win32WindowHandle::new(window).into()) })
  }
}

impl HasDisplayHandle for Aside {
  fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
    Ok(DisplayHandle::windows())
  }
}

impl Drop for Aside {
  fn drop(&mut self) {
    // SAFETY: it was made on this thread, for neither a camera nor a screen leaves it.
    unsafe { DestroyWindow(self.0) };
  }
}

pub fn draws(work: impl FnOnce() -> bool) -> bool {
  work()
}
