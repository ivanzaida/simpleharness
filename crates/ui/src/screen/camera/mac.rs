use std::ffi::c_void;
use std::mem;
use std::ptr::{self, NonNull};

use lurq::raw_window_handle::{
  AppKitWindowHandle, DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
};
use objc2::encode::{Encode, Encoding};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};

use crate::screen::first_thread;

/// Nobody sees it, and it never has the focus.
pub struct Aside {
  window: usize,
  view: NonNull<c_void>,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Rect([f64; 4]);

// SAFETY: it is `CGRect`, a point and a size of two numbers each.
unsafe impl Encode for Rect {
  const ENCODING: Encoding = Encoding::Struct(
    "CGRect",
    &[
      Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]),
      Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]),
    ],
  );
}

impl Aside {
  pub fn hidden() -> Self {
    Self::new((16, 16), false)
  }

  /// All but one point of it. To the Mac it can be seen then, and only so a page of the browser is drawn.
  pub fn past_every_screen(size: (u32, u32)) -> Self {
    Self::new(size, true)
  }

  fn new((width, height): (u32, u32), is_shown: bool) -> Self {
    assert!(
      first_thread::is_free(),
      "a Mac makes a window only on the first thread, and in this program Rust waits there for the tests"
    );
    first_thread::is_an_apps();
    let size = [f64::from(width), f64::from(height)];
    let (window, view) = first_thread::asks(move || {
      const WITHOUT_A_FRAME: usize = 0;
      const BUFFERED: usize = 2;
      const ABOVE_OTHERS: isize = 25;
      // SAFETY: this is the first thread. The window is let go of in `drop`, and not already when it closes.
      unsafe {
        let screen: *mut AnyObject = msg_send![class!(NSScreen), mainScreen];
        let Rect([left, low, wide, _]) = msg_send![screen, frame];
        let at = Rect([left + wide - 1.0, low + 1.0 - size[1], size[0], size[1]]);
        let window: *mut AnyObject = msg_send![class!(NSWindow), alloc];
        let window: *mut AnyObject =
          msg_send![window, initWithContentRect: at, styleMask: WITHOUT_A_FRAME, backing: BUFFERED, defer: false];
        let _: () = msg_send![window, setReleasedWhenClosed: false];
        let _: () = msg_send![window, setIgnoresMouseEvents: true];
        let _: () = msg_send![window, setHasShadow: false];
        // What is seen through covers nothing, for the browser's own window stands in the same corner.
        let _: () = msg_send![window, setOpaque: false];
        let _: () = msg_send![window, setAlphaValue: 0.999_f64];
        let _: () = msg_send![window, setLevel: ABOVE_OTHERS];
        if is_shown {
          let _: () = msg_send![window, orderFrontRegardless];
        }
        let view: *mut AnyObject = msg_send![window, contentView];
        (window as usize, view as usize)
      }
    });
    Self {
      window,
      view: NonNull::new(view as *mut c_void).expect("a window has a view"),
    }
  }
}

impl HasWindowHandle for Aside {
  fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
    // SAFETY: the view is there for as long as this is.
    Ok(unsafe { WindowHandle::borrow_raw(AppKitWindowHandle::new(self.view).into()) })
  }
}

impl HasDisplayHandle for Aside {
  fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
    Ok(DisplayHandle::appkit())
  }
}

impl Drop for Aside {
  fn drop(&mut self) {
    let window = self.window;
    first_thread::asks(move || {
      let window = ptr::with_exposed_provenance_mut::<AnyObject>(window);
      // SAFETY: this is the first thread, and the window was made in `new` and is let go of once.
      unsafe {
        let _: () = msg_send![window, close];
        let _: () = msg_send![window, release];
      }
    });
  }
}

/// A Mac gives a window what is drawn into it only on the first thread.
pub fn draws(work: impl FnOnce() -> bool) -> bool {
  let mut is_drawn = false;
  let work: Box<dyn FnOnce() + '_> = Box::new(|| is_drawn = work());
  // SAFETY: `asks` waits until it is over, so all that it borrows is there, and this thread touches none of it meanwhile.
  let work = unsafe { mem::transmute::<Box<dyn FnOnce() + '_>, Box<dyn FnOnce() + Send>>(work) };
  first_thread::asks(work);
  is_drawn
}
