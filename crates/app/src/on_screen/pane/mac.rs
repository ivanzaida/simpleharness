use std::mem;
use std::sync::Once;

use lurq::app::window::WindowHandle;
use lurq::raw_window_handle::RawWindowHandle;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{MainThreadMarker, msg_send, sel};
use objc2_app_kit::{
  NSApplication, NSApplicationActivationPolicy, NSView, NSWindow, NSWindowAnimationBehavior, NSWindowCollectionBehavior,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::NSString;
use simpleharness_link::on_screen::{Point, WINDOW_PROPERTY};

pub use crate::on_screen::desktop::place;
use crate::on_screen::desktop::{PUT_AWAY, beside, monitors, ours, turned};
use crate::on_screen::place::Area;

pub fn raw(handle: &WindowHandle) -> Option<i64> {
  let RawWindowHandle::AppKit(made) = handle.raw_window_handle()? else {
    return None;
  };
  // SAFETY: this is the first thread, on which lurq takes a window away as well. So the view is there meanwhile.
  let window = unsafe { made.ns_view.cast::<NSView>().as_ref() }.window()?;
  Some(window.windowNumber() as i64).filter(|number| *number > 0)
}

pub fn scale(_: i64) -> f32 {
  1.0
}

pub fn moves(window: i64, wanted: Area) {
  if let Some(window) = ours(window) {
    window.setFrame_display(turned(rect(wanted)), true);
  }
}

fn rect(place: Area) -> CGRect {
  let (width, height) = place.size();
  CGRect {
    origin: CGPoint::new(place.left.into(), place.top.into()),
    size: CGSize::new(width.into(), height.into()),
  }
}

pub fn dress(window: i64) {
  has_no_place_in_the_dock();
  let Some(window) = ours(window) else { return };
  changes_what_windows_do(AsRef::<AnyObject>::as_ref(&*window).class());
  // The hands know by it that the window is one of ours.
  window.setTitle(&NSString::from_str(WINDOW_PROPERTY));
  window.setHasShadow(false);
  window.setAnimationBehavior(NSWindowAnimationBehavior::None);
  window.setCollectionBehavior(
    NSWindowCollectionBehavior::CanJoinAllSpaces
      | NSWindowCollectionBehavior::FullScreenAuxiliary
      | NSWindowCollectionBehavior::Stationary
      | NSWindowCollectionBehavior::IgnoresCycle,
  );
  leaves_the_front_to_others(&window);
  window.setIgnoresMouseEvents(true);
  window.setLevel(PUT_AWAY);
  window.orderFrontRegardless();
  // lurq has made it at a place in pixels.
  let Point { x, y } = beside(&monitors());
  window.setFrame_display(turned(rect(Area::at(x, y, (64, 64)))), true);
}

/// Once more, for winit gives a program one that is started without its bundle.
fn has_no_place_in_the_dock() {
  if let Some(first_thread) = MainThreadMarker::new() {
    let ours = NSApplication::sharedApplication(first_thread);
    if ours.activationPolicy() != NSApplicationActivationPolicy::Accessory {
      ours.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    }
  }
}

/// A window takes the press also where nothing is drawn in it.
pub fn may_be_pressed(window: i64, may: bool) {
  if let Some(window) = ours(window) {
    window.setIgnoresMouseEvents(!may);
  }
}

/// Nothing here cuts a window without drawing it anew. The ends are small, and a press beside them does nothing.
pub fn cut_round(_: i64, _: (i32, i32)) {}

/// The app that the person works with keeps the keyboard when they press Stop.
fn leaves_the_front_to_others(window: &NSWindow) {
  let object: &AnyObject = window;
  // Only a panel can say it in public, and winit makes none.
  let says = sel!(_setPreventsActivation:);
  if object.class().responds_to(says) {
    // SAFETY: it is there, and takes a yes or no.
    let () = unsafe { msg_send![object, _setPreventsActivation: Bool::YES] };
  }
}

/// For all windows of this program at once: the class of a single one belongs to whoever watches it, as winit does.
fn changes_what_windows_do(class: &AnyClass) {
  extern "C-unwind" fn never(_: &AnyObject, _: Sel) -> Bool {
    Bool::NO
  }
  extern "C-unwind" fn as_wanted(_: &AnyObject, _: Sel, wanted: CGRect, _: *const AnyObject) -> CGRect {
    wanted
  }
  static CHANGED: Once = Once::new();
  CHANGED.call_once(|| {
    // SAFETY: the functions take and give what these methods do.
    let (never, as_wanted) = unsafe {
      (
        mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel) -> Bool, Imp>(never),
        mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel, CGRect, *const AnyObject) -> CGRect, Imp>(as_wanted),
      )
    };
    for (asks, answer) in [
      (sel!(canBecomeKeyWindow), never),
      (sel!(canBecomeMainWindow), never),
      // Otherwise none could have its upper edge beside the Dock or in the menu bar.
      (sel!(constrainFrameRect:toScreen:), as_wanted),
    ] {
      if let Some(method) = class.instance_method(asks) {
        // SAFETY: as above.
        unsafe { method.set_implementation(answer) };
      }
    }
  });
}
