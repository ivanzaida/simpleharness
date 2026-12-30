use std::cell::Cell;
use std::mem::MaybeUninit;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSScreen, NSWindow, NSWorkspace};
use objc2_core_foundation::{CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGRect};
use objc2_core_graphics::{
  CGDisplayBounds, CGEvent, CGEventSource, CGEventSourceStateID, CGEventType, CGGetActiveDisplayList, CGMainDisplayID,
  CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo, CGWindowListCreateDescriptionFromArray,
  CGWindowListOption, kCGWindowBounds, kCGWindowIsOnscreen, kCGWindowLayer, kCGWindowName, kCGWindowNumber,
  kCGWindowOwnerName, kCGWindowOwnerPID,
};
use simpleharness_link::on_screen::{Point, WINDOW_PROPERTY};

use super::Around;
use crate::on_screen::place::{Area, Monitor, Seen};

/// Windows stand in layers above each other. These are of the apps, and above them those that float or ask something.
const OF_APPS: std::ops::RangeInclusive<isize> = 0..=8;
const MENU_BAR: isize = 24;
pub const SIGNS: isize = 25;
/// Before all apps like a sign, but none.
pub const PUT_AWAY: isize = 24;
const OUR_NAME: &str = "simpleharness";
const ANY_INPUT: CGEventType = CGEventType(u32::MAX);

#[repr(C)]
struct Serial {
  high: u32,
  low: u32,
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
  fn TransformProcessType(process: *const Serial, to: u32) -> i32;
}

/// The Dock would show the app a second time. AppKit could say it too, but winit wants to be the first that uses that.
pub fn begin() {
  const THIS_PROGRAM: Serial = Serial { high: 0, low: 2 };
  const HAS_NO_PLACE_IN_THE_DOCK: u32 = 4;
  // SAFETY: it only changes how the system shows this program.
  unsafe {
    TransformProcessType(&THIS_PROGRAM, HAS_NO_PLACE_IN_THE_DOCK);
  }
}

pub struct Listed {
  pub window: i64,
  pub process: u32,
  pub layer: isize,
  pub place: Area,
  is_shown: bool,
  pub is_a_mark: bool,
}

pub fn front_first() -> Vec<Listed> {
  let how = CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
  listed(CGWindowListCopyWindowInfo(how, 0))
}

pub fn listed_one(window: i64) -> Option<Listed> {
  let number = usize::try_from(window).ok().filter(|number| *number != 0)?;
  let mut number = std::ptr::without_provenance(number);
  // SAFETY: the array holds a number in the place of a pointer, as the function wants it, so nobody may count uses of it.
  let numbers = unsafe { CFArray::new(None, &mut number, 1, std::ptr::null()) }?;
  // SAFETY: as above.
  let found = unsafe { CGWindowListCreateDescriptionFromArray(Some(&numbers)) };
  listed(found).pop()
}

fn listed(all: Option<CFRetained<CFArray>>) -> Vec<Listed> {
  let Some(all) = all else { return Vec::new() };
  // SAFETY: that is what the window server gives.
  let all = unsafe { all.cast_unchecked::<CFDictionary<CFString, CFType>>() };
  all.iter().filter_map(|about| read(&about)).collect()
}

fn read(about: &CFDictionary<CFString, CFType>) -> Option<Listed> {
  let number = |key: &CFString| about.get(key)?.downcast_ref::<CFNumber>()?.as_i64();
  let mut place = CGRect::default();
  // SAFETY: the names are always there, and the place outlives the call.
  unsafe {
    let bounds = about.get(kCGWindowBounds)?;
    if !CGRectMakeWithDictionaryRepresentation(bounds.downcast_ref::<CFDictionary>(), &mut place) {
      return None;
    }
    let shown = about.get(kCGWindowIsOnscreen);
    let is = |key: &CFString, wanted: &str| {
      let text = about.get(key);
      text.is_some_and(|text| {
        text
          .downcast_ref::<CFString>()
          .is_some_and(|text| text.to_string() == wanted)
      })
    };
    Some(Listed {
      window: number(kCGWindowNumber)?,
      process: number(kCGWindowOwnerPID)? as u32,
      layer: number(kCGWindowLayer)? as isize,
      place: rounded(place),
      is_shown: shown.is_some_and(|shown| shown.downcast_ref().is_some_and(CFBoolean::as_bool)),
      // The title of a window of another program is none of our business.
      is_a_mark: is(kCGWindowOwnerName, OUR_NAME) && is(kCGWindowName, WINDOW_PROPERTY),
    })
  }
}

fn rounded(place: CGRect) -> Area {
  Area {
    left: place.origin.x.round() as i32,
    top: place.origin.y.round() as i32,
    right: (place.origin.x + place.size.width).round() as i32,
    bottom: (place.origin.y + place.size.height).round() as i32,
  }
}

/// AppKit counts from the lower edge of the main screen up, and all others from its upper edge down. It is the same both ways.
pub fn turned(place: CGRect) -> CGRect {
  let mut turned = place;
  turned.origin.y = CGDisplayBounds(CGMainDisplayID()).size.height - place.origin.y - place.size.height;
  turned
}

pub fn ours(window: i64) -> Option<Retained<NSWindow>> {
  NSApplication::sharedApplication(MainThreadMarker::new()?).windowWithWindowNumber(window as isize)
}

pub fn place(window: i64) -> Option<Area> {
  Some(rounded(turned(ours(window)?.frame())))
}

/// In sight, where nothing is drawn in it. macOS lets nobody draw in a window beside all screens or below others.
pub fn beside(monitors: &[Monitor]) -> Point {
  let main = monitors.first().map(|monitor| monitor.whole).unwrap_or_default();
  Point {
    x: main.left,
    y: main.bottom - 64,
  }
}

pub fn seen(window: i64) -> Option<Seen> {
  let about = listed_one(window)?;
  let whole = |display: u32| rounded(CGDisplayBounds(display));
  Some(Seen {
    place: about.place,
    is_in_sight: about.is_shown,
    is_maximized: displays().into_iter().any(|display| about.place.holds(whole(display))),
    is_rounded: true,
    process: about.process,
  })
}

fn displays() -> Vec<u32> {
  let (mut displays, mut count) = ([0; 32], 0);
  // SAFETY: there is room for as many as are asked for.
  unsafe {
    CGGetActiveDisplayList(displays.len() as u32, displays.as_mut_ptr(), &mut count);
  }
  displays[..(count as usize).min(displays.len())].to_vec()
}

/// Everything here is in points, which are the same on every screen: the scale is always 1.
pub fn monitors() -> Vec<Monitor> {
  let Some(first_thread) = MainThreadMarker::new() else {
    return Vec::new();
  };
  let monitor = |screen: Retained<NSScreen>| {
    let whole = rounded(turned(screen.frame()));
    let is_it = |display: &u32| rounded(CGDisplayBounds(*display)) == whole;
    Monitor {
      id: displays().into_iter().find(is_it).unwrap_or_default() as isize,
      whole,
      work: rounded(turned(screen.visibleFrame())),
      scale: 1.0,
    }
  };
  NSScreen::screens(first_thread).into_iter().map(monitor).collect()
}

pub fn around(used: &[i64], monitors: &[Monitor]) -> Around {
  let ours = std::process::id();
  let mut found = Around::default();
  let all = front_first();
  // It is away wherever a window has the whole screen, and there it is no other window's place either.
  let has_a_menu_bar = |monitor: &Monitor| {
    let is_it = |other: &Listed| {
      let (place, whole) = (other.place, monitor.whole);
      other.layer == MENU_BAR
        && place.top == whole.top
        && place.left == whole.left
        && place.height() < whole.height() / 4
    };
    all.iter().any(is_it)
  };
  let mut open: Vec<&Monitor> = monitors.iter().filter(|monitor| !has_a_menu_bar(monitor)).collect();
  for other in &all {
    if other.is_a_mark {
      // Of two that would give way to each other, only one does.
      if other.process < ours && other.layer == SIGNS {
        found.signs_give_way_to.push(other.place);
      }
      continue;
    }
    if !OF_APPS.contains(&other.layer) {
      continue;
    }
    let is_used = used.contains(&other.window);
    open.retain(|monitor| {
      // Beside the camera of a notebook nothing is shown, and the window begins below it.
      let is_filled = !is_used && other.place.holds(monitor.work);
      if is_filled {
        found.filled_by_others.push(monitor.id);
      }
      let is_covered = is_used && other.place.common(monitor.whole).is_some();
      !is_filled && !is_covered
    });
  }
  found
}

pub fn has_no_animations() -> bool {
  NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

/// In milliseconds, which begin again at 0 after 49 days.
pub fn last_input() -> u32 {
  thread_local! {
    static LAST: Cell<u64> = const { Cell::new(0) };
  }
  let since = CGEventSource::seconds_since_last_event_type(CGEventSourceStateID::CombinedSessionState, ANY_INPUT);
  let mut now = MaybeUninit::<libc::timespec>::zeroed();
  // SAFETY: it is written whole, and nothing is a time as well. This clock goes on while the computer sleeps.
  let now = unsafe {
    libc::clock_gettime(libc::CLOCK_MONOTONIC, now.as_mut_ptr());
    now.assume_init()
  };
  let now = now.tv_sec as f64 * 1000.0 + now.tv_nsec as f64 / 1_000_000.0;
  // The two are not asked at the very same moment, so without new input it would go back at times.
  let last = LAST.get().max((now - since * 1000.0) as u64);
  LAST.set(last);
  last as u32
}

pub fn pointer() -> Option<Point> {
  let at = CGEvent::location(CGEvent::new(None).as_deref());
  Some(Point {
    x: at.x as i32,
    y: at.y as i32,
  })
}
