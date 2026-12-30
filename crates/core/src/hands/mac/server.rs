use objc2_core_foundation::{CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGRect};
use objc2_core_graphics::{
  CGDisplayBounds, CGError, CGGetActiveDisplayList, CGMainDisplayID, CGRectMakeWithDictionaryRepresentation,
  CGSessionCopyCurrentDictionary, CGWindowListCopyWindowInfo, CGWindowListCreateDescriptionFromArray,
  CGWindowListOption, kCGWindowAlpha, kCGWindowBounds, kCGWindowIsOnscreen, kCGWindowLayer, kCGWindowName,
  kCGWindowNumber, kCGWindowOwnerPID, kCGWindowSharingState,
};

use super::ax::{Value, rounded};
use crate::hands::{Area, Handle};

/// Windows stand in layers above each other: these are of the apps, and those that float or ask something are higher.
pub const OF_APPS: std::ops::RangeInclusive<i32> = 0..=8;
pub const MENUS: i32 = 101;
/// What the mouse shows when it rests on something.
pub const HINTS: i32 = 200;

#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
  pub handle: Handle,
  pub process: u32,
  pub layer: i32,
  pub place: Area,
  /// Not while it is minimized, hidden or on another desktop.
  pub is_shown: bool,
  pub can_be_seen_through: bool,
  pub title: String,
  /// The app lets nobody else have a picture of it.
  pub is_kept: bool,
}

/// From the front one on.
pub fn shown() -> Vec<Listed> {
  let how = CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
  listed(CGWindowListCopyWindowInfo(how, 0))
}

pub fn all() -> Vec<Listed> {
  listed(CGWindowListCopyWindowInfo(
    CGWindowListOption::ExcludeDesktopElements,
    0,
  ))
}

/// Also one that is not shown just now.
pub fn one(window: Handle) -> Option<Listed> {
  let mut number = std::ptr::without_provenance(usize::try_from(window.0).ok().filter(|number| *number != 0)?);
  // SAFETY: the array holds a number in the place of a pointer, as the function wants it, so nobody may count uses of it.
  let numbers = unsafe { CFArray::new(None, &mut number, 1, std::ptr::null()) }?;
  // SAFETY: as above.
  let found = unsafe { CGWindowListCreateDescriptionFromArray(Some(&numbers)) };
  listed(found).into_iter().next()
}

fn listed(all: Option<CFRetained<CFArray>>) -> Vec<Listed> {
  let Some(all) = all else { return Vec::new() };
  // SAFETY: that is what the window server gives.
  let all = unsafe { all.cast_unchecked::<CFDictionary<CFString, CFType>>() };
  all.iter().filter_map(|about| read(&about)).collect()
}

fn read(about: &CFDictionary<CFString, CFType>) -> Option<Listed> {
  let number = |key: &CFString| about.get(key)?.downcast_ref::<CFNumber>()?.as_f64();
  let flag = |key: &CFString| Some(about.get(key)?.downcast_ref::<CFBoolean>()?.as_bool());
  let mut place = CGRect::default();
  // SAFETY: they are names that are always there, and the place outlives the call.
  unsafe {
    let bounds = about.get(kCGWindowBounds)?;
    if !CGRectMakeWithDictionaryRepresentation(bounds.downcast_ref::<CFDictionary>(), &mut place) {
      return None;
    }
    let title = about.get(kCGWindowName);
    Some(Listed {
      handle: Handle(number(kCGWindowNumber)? as isize),
      process: number(kCGWindowOwnerPID)? as u32,
      layer: number(kCGWindowLayer)? as i32,
      place: rounded(place),
      is_shown: flag(kCGWindowIsOnscreen).unwrap_or(false),
      can_be_seen_through: number(kCGWindowAlpha).is_some_and(|alpha| alpha <= 0.0),
      title: title
        .and_then(|title| Some(title.downcast_ref::<CFString>()?.to_string()))
        .unwrap_or_default(),
      is_kept: number(kCGWindowSharingState) == Some(0.0),
    })
  }
}

/// Who is logged in, whether the screen is locked, and more of the kind.
pub struct Session(CFRetained<CFDictionary<CFString, CFType>>);

/// `None` if nobody is logged in where we run.
pub fn session() -> Option<Session> {
  let about = CGSessionCopyCurrentDictionary()?;
  // SAFETY: the keys of it are texts.
  Some(Session(unsafe { CFRetained::cast_unchecked(about) }))
}

impl Session {
  pub fn number(&self, key: &str) -> Option<f64> {
    Value::from(self.0.get(&CFString::from_str(key))?).number()
  }

  pub fn is(&self, key: &str) -> bool {
    self.number(key).is_some_and(|number| number != 0.0)
  }
}

pub fn screens() -> Vec<Area> {
  let mut displays = [0; 16];
  let mut count = 0;
  // SAFETY: there is room for as many as are asked for.
  let asked = unsafe { CGGetActiveDisplayList(displays.len() as u32, displays.as_mut_ptr(), &mut count) };
  if asked != CGError::Success {
    return Vec::new();
  }
  let known = displays.iter().take(count as usize);
  known.map(|display| rounded(CGDisplayBounds(*display))).collect()
}

/// Whoever has never asked for a screen is refused by some parts of the system, and one of them ends the program for it.
pub fn begin() {
  CGMainDisplayID();
}
