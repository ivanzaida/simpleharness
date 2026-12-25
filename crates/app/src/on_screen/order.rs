use std::iter::successors;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{
  GW_HWNDPREV, GW_OWNER, GWL_STYLE, GetWindow, GetWindowLongPtrW, GetWindowThreadProcessId, HWND_NOTOPMOST,
  HWND_TOPMOST, IsWindowVisible, SET_WINDOW_POS_FLAGS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE,
  SetWindowPos, WS_CAPTION, WS_EX_TOPMOST,
};

use super::desktop::{class, extended_style, has_our_mark, hwnd, is_seen, lets_the_pointer_through, place, process};

const MOST_OWNERS: usize = 16;
const MOST_ABOVE: usize = 1000;
/// Menus, lists that have dropped down and tooltips need not have an owner.
const WITHOUT_OWNER: [&str; 3] = ["#32768", "ComboLBox", "tooltips_class32"];

const STAYS: SET_WINDOW_POS_FLAGS = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;

pub fn is_topmost(window: i64) -> bool {
  extended_style(hwnd(window)) & WS_EX_TOPMOST != 0
}

/// Windows counts from the front, so it is the one before. `None` for the very first, and for one that is gone.
fn above(window: i64) -> Option<i64> {
  // SAFETY: a window that is gone has none above it.
  let above = unsafe { GetWindow(hwnd(window), GW_HWNDPREV) };
  (!above.is_null()).then_some(above as i64)
}

fn all_above(window: i64) -> impl Iterator<Item = i64> {
  successors(above(window), |other| above(*other)).take(MOST_ABOVE)
}

/// Another program like this one can have a frame around the same window. The two would push each other away for ever.
pub fn is_right_above(ours: i64, below: i64) -> bool {
  all_above(below).find(|other| *other == ours || !has_our_mark(hwnd(*other))) == Some(ours)
}

/// `false` for a place behind a window of a program with more rights than ours, which Windows refuses.
fn put_behind(ours: i64, front: HWND) -> bool {
  // SAFETY: `ours` is a window of this thread, and one that is gone is an error like any other.
  unsafe { SetWindowPos(hwnd(ours), front, 0, 0, 0, 0, STAYS) != 0 }
}

/// `false` if a window that covers `below` still lies under it. That can only be one of a program with more rights.
pub fn put_right_above(ours: i64, below: i64) -> bool {
  if !is_right_above(ours, below) {
    // A window that is not topmost gets below all that are, wherever it is put among them.
    if is_topmost(below) && !is_topmost(ours) {
      put_behind(ours, HWND_TOPMOST);
    }
    put_near(ours, below);
  }
  let mut between = all_above(below).take_while(|other| *other != ours);
  !between.any(|other| covers(other, below))
}

fn put_near(ours: i64, below: i64) {
  // Behind the one that is above it, and not `HWND_TOP`: that Windows takes for below the window in front, as long as this
  // program is not the one that the person has used last.
  for other in all_above(below) {
    if other == ours || put_behind(ours, hwnd(other)) {
      return;
    }
    if is_topmost(other) && !is_topmost(below) {
      break;
    }
  }
  put_behind(ours, HWND_TOPMOST);
  if !is_topmost(below) {
    // Has no effect on one that is not topmost.
    put_behind(ours, HWND_NOTOPMOST);
  }
}

fn covers(other: i64, below: i64) -> bool {
  let place = |window: i64| place(hwnd(window));
  is_seen(hwnd(other))
    && !lets_the_pointer_through(hwnd(other))
    && place(other).is_some_and(|other| place(below).is_some_and(|below| other.common(below).is_some()))
}

pub fn put_before_all(ours: i64) {
  put_behind(ours, HWND_TOPMOST);
}

/// The front one of `below` and what belongs to `window` and lies above that: its menus, lists and tooltips, but no dialog, for
/// that is a window like any other.
pub fn front_of(window: i64, below: i64) -> i64 {
  let has_caption = |other: i64| {
    // SAFETY: a window that is gone has no style.
    let style = unsafe { GetWindowLongPtrW(hwnd(other), GWL_STYLE) } as u32;
    style & WS_CAPTION == WS_CAPTION
  };
  let (its_process, its_thread) = (process(hwnd(window)), thread(window));
  let belongs = |other: i64| {
    // SAFETY: it only asks.
    let is_visible = unsafe { IsWindowVisible(hwnd(other)) } != 0;
    if !is_visible || process(hwnd(other)) != its_process || has_caption(other) {
      return false;
    }
    let mut owners = owners(other).peekable();
    match owners.peek() {
      None => thread(other) == its_thread && WITHOUT_OWNER.contains(&&*class(hwnd(other))),
      Some(_) => owners.any(|owner| owner == window),
    }
  };
  all_above(below).filter(|other| belongs(*other)).last().unwrap_or(below)
}

fn owners(window: i64) -> impl Iterator<Item = i64> {
  let owner = |window: &i64| {
    // SAFETY: a window that is gone has none.
    let owner = unsafe { GetWindow(hwnd(*window), GW_OWNER) };
    (!owner.is_null()).then_some(owner as i64)
  };
  // Nothing keeps a program from making two windows the owners of each other.
  successors(owner(&window), owner).take(MOST_OWNERS)
}

fn thread(window: i64) -> u32 {
  // SAFETY: a window that is gone has none.
  unsafe { GetWindowThreadProcessId(hwnd(window), null_mut()) }
}
