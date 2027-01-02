use std::ffi::c_int;
use std::time::Duration;

use simpleharness_link::on_screen::WINDOW_PROPERTY;

use super::look::popups_front_first;
use super::mac::{ax, known, server};
use super::{Area, Handle};

/// As long as the line in a field is there and as long as it is gone, and it fades from one to the other.
const BLINKS: Duration = Duration::from_millis(600);
const FADES: Duration = Duration::from_millis(1_500);

#[repr(C)]
#[derive(Default)]
struct Serial {
  high: u32,
  low: u32,
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
  fn GetFrontProcess(serial: *mut Serial) -> i16;
  fn GetProcessPID(serial: *const Serial, process: *mut c_int) -> i32;
}

/// `NSWorkspace` knows it too, but learns of a change only in a program that listens for it on its first thread.
pub fn front_process() -> Option<u32> {
  let (mut serial, mut process) = (Serial::default(), 0);
  // SAFETY: both outlive the calls.
  let asked = unsafe { GetFrontProcess(&mut serial) == 0 && GetProcessPID(&serial, &mut process) == 0 };
  u32::try_from(process).ok().filter(|process| asked && *process > 0)
}

/// Also a sheet or what else lies over the window of an app, but no menu.
pub fn front() -> Option<Handle> {
  front_of(front_process()?)
}

/// The one with the keyboard. A panel with tools or the button of the Writing Tools lies above it and never has that.
fn front_of(process: u32) -> Option<Handle> {
  let mut windows = server::shown();
  windows.retain(|window| window.process == process && server::OF_APPS.contains(&window.layer) && !is_ours(window));
  let first = windows.first()?.handle;
  let focused = || ax::app(process)?.element("AXFocusedWindow")?.window();
  let is_one = |focused: &Handle| windows.iter().any(|window| window.handle == *focused);
  let used = (windows.len() > 1).then(focused).flatten().filter(is_one);
  Some(goes_in_front(used.unwrap_or(first)))
}

/// What lies over the window comes to the front with it, and then that is the one in front.
pub fn goes_in_front(window: Handle) -> Handle {
  let is_one = |popup: &Handle| server::one(*popup).is_some_and(|popup| server::OF_APPS.contains(&popup.layer));
  popups_front_first(window).into_iter().find(is_one).unwrap_or(window)
}

/// Also while it is hidden.
pub fn exists(window: Handle) -> bool {
  server::one(window).is_some()
}

/// Also while it is minimized. Not on another desktop.
pub fn is_visible(window: Handle) -> bool {
  server::one(window).is_some_and(|about| about.is_shown || known::is_put_away(window))
}

/// Or its app is hidden, which looks the same and is undone in the same way.
pub fn is_minimized(window: Handle) -> bool {
  server::one(window).is_some_and(|about| !about.is_shown) && known::is_put_away(window)
}

pub fn place_in_sight(window: Handle) -> Area {
  server::one(window).map(|about| about.place).unwrap_or_default()
}

pub fn place_with_edges(window: Handle) -> Area {
  place_in_sight(window)
}

/// No window stands inside another one here.
pub fn root(window: Handle) -> Option<Handle> {
  (window != Handle::default()).then_some(window)
}

pub fn shows_an_agent(window: Handle) -> bool {
  server::one(window).is_some_and(|window| is_ours(&window))
}

pub fn is_ours(window: &server::Listed) -> bool {
  window.title == WINDOW_PROPERTY
}

/// The window server tells nobody which one belongs to which.
pub fn owners_from_the_nearest(_: Handle) -> Vec<Handle> {
  Vec::new()
}

/// Of its program: here the keyboard belongs to all of an app.
pub fn thread_of(window: Handle) -> u32 {
  process_of(window)
}

/// `0` if the window is gone.
pub fn process_of(window: Handle) -> u32 {
  server::one(window).map_or(0, |window| window.process)
}

pub struct Keyboard {
  pub focus: Option<Handle>,
  pub active: Option<Handle>,
}

/// `0` stands for the app in front.
pub fn keyboard_in(process: u32) -> Option<Keyboard> {
  let window = match process {
    0 => front(),
    process => front_of(process),
  };
  window.map(|window| Keyboard {
    focus: Some(window),
    active: Some(window),
  })
}

pub fn blinks_every() -> Duration {
  BLINKS
}

/// The title and the buttons of a window change their colours step by step after it is in front.
pub fn fades_to_the_front_within() -> Duration {
  FADES
}
