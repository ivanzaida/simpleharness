use objc2::msg_send;
use objc2_app_kit::{NSWindow, NSWorkspace};
use objc2_core_foundation::CGPoint;
use objc2_core_graphics::{
  CGDisplayBounds, CGEvent, CGEventFlags, CGEventSource, CGEventSourceStateID, CGMainDisplayID,
};

use super::Desktop;
use crate::hands::act::keys::Layout;
use crate::hands::act::person::Person;
use crate::hands::look::popups_front_first;
use crate::hands::mac::ax::{self, Element, Value};
use crate::hands::mac::{bundle, known, server};
use crate::hands::{Handle, Point};

/// Not `universalAccessAuthWarn`: its window stays behind the others after the person has allowed us, for days.
const ASK_ABOUT_RIGHTS: [&str; 2] = ["SecurityAgent", "coreautha"];

pub const HELD: CGEventFlags = CGEventFlags(
  CGEventFlags::MaskShift.0 | CGEventFlags::MaskControl.0 | CGEventFlags::MaskAlternate.0 | CGEventFlags::MaskCommand.0,
);

pub fn desktop() -> Desktop {
  let Some(session) = server::session() else {
    return Desktop::Unavailable("nobody is logged in here".into());
  };
  if session.is("CGSSessionScreenIsLocked") || !session.is("kCGSSessionOnConsoleKey") {
    return Desktop::Locked;
  }
  let asks = |window: &server::Listed| {
    let file = bundle::file_of(window.process);
    let name = file.as_deref().and_then(|file| file.file_name()?.to_str());
    name.is_some_and(|name| ASK_ABOUT_RIGHTS.contains(&name))
  };
  match server::shown().iter().any(asks) {
    true => Desktop::Consent,
    false => Desktop::Free,
  }
}

/// macOS lets a program do it that may use the apps of the person, whichever one is in front.
pub fn bring(window: Handle) {
  let Some(element) = element_behind(window) else {
    return;
  };
  let yes = Value::of_flag(true);
  let _ = element.does("AXRaise", ax::LONGEST);
  let _ = element.set("AXMain", &yes);
  if let Some(app) = ax::app(element.process()) {
    let _ = app.set("AXFrontmost", &yes);
  }
}

/// A sheet or a menu comes with the window that it belongs to.
fn element_behind(window: Handle) -> Option<Element> {
  known::element(window).or_else(|| {
    let process = server::one(window)?.process;
    let mut all = server::shown().into_iter();
    let has_it = |other: &server::Listed| {
      other.process == process && known::is_a_window(other) && popups_front_first(other.handle).contains(&window)
    };
    known::element(all.find(has_it)?.handle)
  })
}

/// Those that let clicks through are left out, as they are for a click.
pub fn window_at(point: Point) -> Option<Handle> {
  let height = CGDisplayBounds(CGMainDisplayID()).size.height;
  // Counted from below, and the point is the middle of what it stands for.
  let at = CGPoint::new(f64::from(point.x) + 0.5, height - f64::from(point.y) - 0.5);
  // SAFETY: it takes a place and a number and gives a number, and asks nothing but the window server.
  let number: isize = unsafe {
    let class = <NSWindow as objc2::ClassType>::class();
    msg_send![class, windowNumberAtPoint: at, belowWindowWithWindowNumber: 0isize]
  };
  (number > 0).then_some(Handle(number))
}

pub fn pointer() -> Option<Point> {
  let at = CGEvent::location(Some(&*CGEvent::new(None)?));
  Some(Point {
    x: at.x.floor() as i32,
    y: at.y.floor() as i32,
  })
}

pub fn is_modifier_held() -> bool {
  CGEventSource::flags_state(CGEventSourceStateID::HIDSystemState).intersects(HELD)
}

pub fn has_no_animations() -> bool {
  NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

/// A sign is sent as itself, whatever the keyboard has on it.
pub fn layout(_: &Person, _: Handle) -> Option<Box<dyn Layout>> {
  None
}
