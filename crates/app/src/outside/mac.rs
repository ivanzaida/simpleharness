use std::ffi::{CString, c_void};
use std::process::Command;

use lurq::app::window::WindowHandle;
use lurq::raw_window_handle::RawWindowHandle;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};

use super::Strip;

#[repr(C)]
#[derive(Clone, Copy)]
struct Rect {
  x: f64,
  y: f64,
  width: f64,
  height: f64,
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
  fn CGGetOnlineDisplayList(most: u32, screens: *mut u32, count: *mut u32) -> i32;
  safe fn CGDisplayBounds(screen: u32) -> Rect;
  safe fn CGDisplayCopyDisplayMode(screen: u32) -> *mut c_void;
  fn CGDisplayModeGetPixelWidth(mode: *mut c_void) -> usize;
  fn CGDisplayModeRelease(mode: *mut c_void);
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
  static NSApp: *mut AnyObject;
}

unsafe extern "C" {
  static _dispatch_main_q: c_void;
  fn dispatch_async_f(queue: *const c_void, context: *mut c_void, work: extern "C" fn(*mut c_void));
}

pub fn is_on_a_screen(strip: Strip) -> bool {
  const MOST: u32 = 32;
  let (mut screens, mut count) = ([0; MOST as usize], 0);
  // SAFETY: there is room for as many as is said. Those that sleep are in this list, and not in that of the active ones.
  if unsafe { CGGetOnlineDisplayList(MOST, screens.as_mut_ptr(), &mut count) } != 0 {
    return false;
  }
  let screens = &screens[..(count as usize).min(screens.len())];
  screens.iter().any(|screen| {
    let (at, scale) = (CGDisplayBounds(*screen), scale_of(*screen));
    let (left, top) = (at.x * scale, at.y * scale);
    let (right, bottom) = (left + at.width * scale, top + at.height * scale);
    f64::from(strip.left) < right
      && f64::from(strip.right) > left
      && f64::from(strip.top) < bottom
      && f64::from(strip.bottom) > top
  })
}

fn scale_of(screen: u32) -> f64 {
  let mode = CGDisplayCopyDisplayMode(screen);
  if mode.is_null() {
    return 1.0;
  }
  // SAFETY: it is there, and ours to let go.
  let pixels = unsafe {
    let pixels = CGDisplayModeGetPixelWidth(mode);
    CGDisplayModeRelease(mode);
    pixels
  };
  let points = CGDisplayBounds(screen).width;
  if points > 0.0 { pixels as f64 / points } else { 1.0 }
}

pub fn is_in_front(window: &WindowHandle) -> bool {
  let info = window.info();
  info.is_focused && !info.is_minimized
}

pub fn to_front(window: &WindowHandle) {
  let window = Box::into_raw(Box::new(window.clone()));
  // AppKit wants to be asked on the first thread, and whoever comes here can be on any.
  // SAFETY: the queue is there as long as the program, and `bring` takes the box over.
  unsafe { dispatch_async_f(&raw const _dispatch_main_q, window.cast(), bring) };
}

extern "C" fn bring(window: *mut c_void) {
  // SAFETY: it comes from `to_front`, once.
  let window = unsafe { Box::from_raw(window.cast::<WindowHandle>()) };
  let Some(RawWindowHandle::AppKit(handle)) = window.raw_window_handle() else {
    return;
  };
  let view = handle.ns_view.as_ptr().cast::<AnyObject>();
  // SAFETY: this is the first thread, on which lurq takes a window away as well. So the view is there meanwhile, and asked
  // only for what every view and window has.
  unsafe {
    let window: *mut AnyObject = msg_send![view, window];
    if window.is_null() || NSApp.is_null() {
      return;
    }
    let (is_small, is_visible): (bool, bool) = (msg_send![window, isMiniaturized], msg_send![window, isVisible]);
    // One that is only just being made comes by itself, once it has its place.
    if !is_small && !is_visible {
      return;
    }
    if is_small {
      let _: () = msg_send![window, deminiaturize: std::ptr::null::<AnyObject>()];
    }
    let _: () = msg_send![NSApp, activateIgnoringOtherApps: true];
    let _: () = msg_send![window, makeKeyAndOrderFront: std::ptr::null::<AnyObject>()];
  }
}

/// Not with `open`, which starts a program that has taken the place of the folder. This only shows what is in it.
pub fn show_folder(folder: &str) {
  let Ok(folder) = CString::new(folder) else { return };
  objc2::rc::autoreleasepool(|_| {
    // SAFETY: the text ends with a zero, and all that is made here is there until the pool is drained.
    let is_shown: bool = unsafe {
      let path: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: folder.as_ptr()];
      let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
      msg_send![workspace, selectFile: std::ptr::null::<AnyObject>(), inFileViewerRootedAtPath: path]
    };
    if !is_shown {
      tracing::warn!("the Finder cannot show the folder");
    }
  });
}

/// With `-t` it is the editor for texts: the program that JavaScript belongs to can execute the file.
pub fn edit_script(file: &str) {
  match Command::new("/usr/bin/open").args(["-t", file]).status() {
    Ok(status) if status.success() => {}
    Ok(status) => tracing::warn!("no editor opens the script: {status}"),
    Err(error) => tracing::warn!("no editor opens the script: {error}"),
  }
}
