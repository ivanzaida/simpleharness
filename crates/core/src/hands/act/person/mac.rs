use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use objc2::rc::autoreleasepool;
use objc2_core_foundation::{CFMachPort, CFRetained, CFRunLoop, kCFRunLoopDefaultMode};
use objc2_core_graphics::{
  CGEvent, CGEventField, CGEventFlags, CGEventMask, CGEventSource, CGEventSourceStateID, CGEventTapLocation,
  CGEventTapOptions, CGEventTapPlacement, CGEventTapProxy, CGEventType, CGMouseButton,
};

use super::{Heard, Touch};
use crate::hands::act::desk::{HELD, window_at};
use crate::hands::act::input::button_of;
use crate::hands::act::keys::{Key, SPACE, TAB};
use crate::hands::{Handle, Point, window};

const LOOKS_EVERY: Duration = Duration::from_millis(50);
const ESCAPE: u16 = 53;
const ENTERS: [u16; 2] = [36, 76];
/// The key beside the 1 goes through the windows of an app.
const SWITCH_WITH_CMD: [u16; 3] = [TAB.0, SPACE.0, 50];
const ARROWS: std::ops::RangeInclusive<u16> = 123..=126;
const HEARD: [CGEventType; 14] = [
  CGEventType::KeyDown,
  CGEventType::KeyUp,
  CGEventType::FlagsChanged,
  CGEventType::MouseMoved,
  CGEventType::LeftMouseDown,
  CGEventType::LeftMouseUp,
  CGEventType::LeftMouseDragged,
  CGEventType::RightMouseDown,
  CGEventType::RightMouseUp,
  CGEventType::RightMouseDragged,
  CGEventType::OtherMouseDown,
  CGEventType::OtherMouseUp,
  CGEventType::OtherMouseDragged,
  CGEventType::ScrollWheel,
];
/// Of whatever kind.
const ANY_INPUT: CGEventType = CGEventType(u32::MAX);
const REAL: CGEventSourceStateID = CGEventSourceStateID::HIDSystemState;

pub fn idle_so_far() -> Duration {
  let idle = CGEventSource::seconds_since_last_event_type(REAL, ANY_INPUT);
  Duration::try_from_secs_f64(idle).unwrap_or_default()
}

/// A key or a button that is not ours.
pub fn is_held(ours: Option<Key>) -> bool {
  let ours = ours.and_then(button_of);
  let is_down = |button: u32| {
    let button = CGMouseButton(button);
    Some(button) != ours && CGEventSource::button_state(REAL, button)
  };
  CGEventSource::flags_state(REAL).intersects(HELD) || (0..5).any(is_down)
}

pub struct Ear {
  is_over: Arc<AtomicBool>,
  listens: JoinHandle<()>,
}

/// What macOS gives back to us with each key.
struct Listens {
  heard: Arc<Heard>,
  is_off: AtomicBool,
}

impl Ear {
  /// Nothing is pressed unheard any more once this is back.
  pub fn opens(heard: Arc<Heard>) -> Option<Self> {
    let (begun, begins) = mpsc::channel();
    let is_over = Arc::new(AtomicBool::new(false));
    let ends = is_over.clone();
    let listens = thread::spawn(move || listen(heard, &begun, &ends));
    begins.recv().ok()?.then_some(Self { is_over, listens })
  }

  pub fn closes(self) {
    self.is_over.store(true, Ordering::Relaxed);
    let _ = self.listens.join();
  }
}

fn listen(heard: Arc<Heard>, begun: &Sender<bool>, is_over: &AtomicBool) {
  let listens = Listens {
    heard: heard.clone(),
    is_off: AtomicBool::new(false),
  };
  // SAFETY: `listens` stays where it is until the tap is gone, at the end of this function.
  let Some(tap) = (unsafe { tapped(&listens) }) else {
    let _ = begun.send(false);
    return;
  };
  let source = CFMachPort::new_run_loop_source(None, Some(&tap), 0);
  // SAFETY: the name is always there.
  let mode = unsafe { kCFRunLoopDefaultMode };
  let (Some(source), Some(ours)) = (source, CFRunLoop::current()) else {
    tap.invalidate();
    let _ = begun.send(false);
    return;
  };
  ours.add_source(Some(&source), mode);
  CGEvent::tap_enable(&tap, true);
  let _ = begun.send(true);
  let mut next = Instant::now();
  while !is_over.load(Ordering::Relaxed) {
    let left = next.saturating_duration_since(Instant::now());
    autoreleasepool(|_| CFRunLoop::run_in_mode(mode, left.as_secs_f64(), true));
    if listens.is_off.swap(false, Ordering::Relaxed) {
      CGEvent::tap_enable(&tap, true);
    }
    if Instant::now() >= next {
      heard.looks_at_the_front();
      next = Instant::now() + LOOKS_EVERY;
    }
  }
  ours.remove_source(Some(&source), mode);
  tap.invalidate();
}

/// Only to listen, if macOS lets us: then nothing of the person waits for this thread.
///
/// # Safety
/// `listens` has to stay until the tap is invalidated.
unsafe fn tapped(listens: &Listens) -> Option<CFRetained<CFMachPort>> {
  let mask: CGEventMask = HEARD.iter().map(|kind| 1 << kind.0).sum();
  let about = std::ptr::from_ref(listens).cast_mut().cast();
  let ways = [CGEventTapOptions::ListenOnly, CGEventTapOptions::Default];
  // SAFETY: the function takes what is said here, and the caller has promised that what it points to stays.
  ways.into_iter().find_map(|way| unsafe {
    CGEvent::tap_create(
      CGEventTapLocation::SessionEventTap,
      CGEventTapPlacement::HeadInsertEventTap,
      way,
      mask,
      Some(hears),
      about,
    )
  })
}

unsafe extern "C-unwind" fn hears(
  _: CGEventTapProxy,
  kind: CGEventType,
  event: NonNull<CGEvent>,
  about: *mut c_void,
) -> *mut CGEvent {
  // SAFETY: it is what `tapped` was given, and is there as long as the tap is.
  let listens = unsafe { &*about.cast::<Listens>() };
  if [CGEventType::TapDisabledByTimeout, CGEventType::TapDisabledByUserInput].contains(&kind) {
    listens.is_off.store(true, Ordering::Relaxed);
    return event.as_ptr();
  }
  // SAFETY: macOS keeps it until we return.
  let seen = Some(unsafe { event.as_ref() });
  let number = |field| CGEvent::integer_value_field(seen, field);
  let touch = match kind {
    CGEventType::KeyDown => {
      let held = CGEventSource::flags_state(REAL);
      let front = window::front().unwrap_or_default();
      touch_of(
        number(CGEventField::KeyboardEventKeycode) as u16,
        CGEvent::flags(seen),
        held,
        front,
      )
    }
    CGEventType::KeyUp | CGEventType::FlagsChanged => Touch::Other,
    CGEventType::LeftMouseDown | CGEventType::RightMouseDown | CGEventType::OtherMouseDown => {
      let at = CGEvent::location(seen);
      touch_of_a_click(window_at(Point {
        x: at.x.floor() as i32,
        y: at.y.floor() as i32,
      }))
    }
    _ => Touch::Mouse,
  };
  listens
    .heard
    .hears(number(CGEventField::EventSourceUserData) as usize, touch);
  event.as_ptr()
}

/// What is really held can be less than what the app sees, for an agent may hold a key just now.
fn touch_of(key: u16, seen: CGEventFlags, held: CGEventFlags, front: Handle) -> Touch {
  let [cmd, ctrl] = [CGEventFlags::MaskCommand, CGEventFlags::MaskControl];
  let is_a_command = seen.intersects(cmd | ctrl);
  match key {
    ESCAPE if held.contains(cmd) => Touch::Switch,
    ESCAPE => Touch::Esc(front),
    _ if held.contains(cmd) && SWITCH_WITH_CMD.contains(&key) => Touch::Switch,
    _ if held.contains(ctrl) && ARROWS.contains(&key) => Touch::Switch,
    _ if is_a_command || ENTERS.contains(&key) => Touch::Command(front),
    _ => Touch::Key(front),
  }
}

/// What shows an agent never comes to the front, so whoever clicks on it stays where they were.
fn touch_of_a_click(on: Option<Handle>) -> Touch {
  match on {
    Some(on) if window::shows_an_agent(on) => Touch::Mouse,
    on => Touch::Click(on.unwrap_or_default()),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn hands_know_the_keys_that_lead_to_another_window() {
    let front = Handle(7);
    let none = CGEventFlags(0);
    let [cmd, ctrl, alt] = [
      CGEventFlags::MaskCommand,
      CGEventFlags::MaskControl,
      CGEventFlags::MaskAlternate,
    ];
    for (key, held, touch) in [
      (0, none, Touch::Key(front)),
      (0, alt, Touch::Key(front)),
      (0, cmd, Touch::Command(front)),
      (0, ctrl, Touch::Command(front)),
      (36, none, Touch::Command(front)),
      (76, none, Touch::Command(front)),
      (TAB.0, none, Touch::Key(front)),
      (TAB.0, cmd, Touch::Switch),
      (SPACE.0, cmd, Touch::Switch),
      (124, ctrl, Touch::Switch),
      (124, cmd, Touch::Command(front)),
      (ESCAPE, none, Touch::Esc(front)),
      (ESCAPE, cmd | alt, Touch::Switch),
    ] {
      assert_eq!(touch_of(key, held, held, front), touch, "{key} {held:?}");
    }
  }

  #[test]
  fn hands_stop_by_esc_also_while_they_hold_a_key() {
    let front = Handle(7);
    let is = touch_of(ESCAPE, CGEventFlags::MaskCommand, CGEventFlags(0), front);
    assert_eq!(is, Touch::Esc(front));
  }
}
