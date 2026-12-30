use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::ax::{self, Element, Fault};
use super::bundle::works_for;
use super::server::{self, Listed};
use crate::hands::Handle;

/// To ask an app costs a while, and one look at the windows asks for all of them many times.
const STILL_NEW: Duration = Duration::from_millis(500);
const SMALLEST: i32 = 40;

/// The windows that apps have named themselves, by the number that the window server has for them.
static WINDOWS: LazyLock<Mutex<HashMap<Handle, Element>>> = LazyLock::new(Mutex::default);
static NO_WINDOWS: LazyLock<Mutex<HashMap<Handle, Instant>>> = LazyLock::new(Mutex::default);
type Those = (Instant, Vec<Handle>);
static PUT_AWAY: LazyLock<Mutex<HashMap<u32, Those>>> = LazyLock::new(Mutex::default);

fn lock<T>(what: &'static LazyLock<Mutex<T>>) -> MutexGuard<'static, T> {
  what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `None` for a menu, a sheet and all else that an app does not count among its windows.
pub fn element_of(window: &Listed) -> Option<Element> {
  if let Some(known) = lock(&WINDOWS).get(&window.handle) {
    return Some(known.clone());
  }
  let is_none = lock(&NO_WINDOWS)
    .get(&window.handle)
    .is_some_and(|asked| asked.elapsed() < STILL_NEW);
  if is_none || !server::OF_APPS.contains(&window.layer) {
    return None;
  }
  for (handle, element) in windows_of(window.process) {
    lock(&WINDOWS).insert(handle, element);
  }
  let found = lock(&WINDOWS).get(&window.handle).cloned();
  if found.is_none() {
    let mut without = lock(&NO_WINDOWS);
    without.retain(|_, asked| asked.elapsed() < STILL_NEW);
    without.insert(window.handle, Instant::now());
  }
  found
}

pub fn element(window: Handle) -> Option<Element> {
  let known = lock(&WINDOWS).get(&window).cloned();
  known.or_else(|| element_of(&server::one(window)?))
}

pub fn is_a_window(window: &Listed) -> bool {
  element_of(window).is_some()
}

fn windows_of(process: u32) -> Vec<(Handle, Element)> {
  let Some(app) = ax::app(process) else {
    return Vec::new();
  };
  let mut found = app.elements("AXWindows");
  found.extend(
    ["AXFocusedWindow", "AXMainWindow"]
      .iter()
      .filter_map(|which| app.element(which)),
  );
  // The one with the focus can be a sheet, which stands inside of another window.
  found.retain(|window| window.text("AXRole").as_deref() == Some("AXWindow"));
  found
    .into_iter()
    .filter_map(|window| Some((window.window()?, window)))
    .collect()
}

/// Minimized, or of an app that is hidden. One of an app that does not answer counts as what it was.
pub fn is_put_away(window: Handle) -> bool {
  let Some(element) = element(window) else {
    return false;
  };
  match element.get("AXMinimized") {
    Err(Fault::Late) => true,
    Err(Fault::Gone) => false,
    minimized => {
      minimized.is_ok_and(|value| value.flag() == Some(true))
        || ax::app(element.process()).is_some_and(|app| app.flag("AXHidden") == Some(true))
    }
  }
}

/// Those that the person can bring back with a click in the Dock. `is_asked` says which programs are of interest.
pub fn put_away(is_asked: impl Fn(u32) -> bool) -> Vec<Handle> {
  let mut candidates: HashMap<u32, Vec<Listed>> = HashMap::new();
  let all = server::all().into_iter().filter(|window| {
    let is_large = window.place.width >= SMALLEST && window.place.height >= SMALLEST;
    !window.is_shown && is_large && window.layer == 0 && !window.can_be_seen_through
  });
  for window in all {
    candidates.entry(works_for(window.process)).or_default().push(window);
  }
  let mut found = Vec::new();
  for (process, windows) in candidates {
    let known = lock(&PUT_AWAY).get(&process).cloned();
    let known = known
      .filter(|(asked, _)| asked.elapsed() < STILL_NEW)
      .map(|(_, known)| known);
    let those = match known {
      Some(known) => known,
      None if !is_asked(process) => continue,
      None => {
        let those = windows
          .iter()
          .filter(|window| is_a_window(window))
          .map(|window| window.handle);
        let those: Vec<_> = those.filter(|window| is_put_away(*window)).collect();
        lock(&PUT_AWAY).insert(process, (Instant::now(), those.clone()));
        those
      }
    };
    found.extend(those);
  }
  lock(&PUT_AWAY).retain(|_, (asked, _)| asked.elapsed() < STILL_NEW);
  found
}

pub fn has_come_back() {
  lock(&PUT_AWAY).clear();
}

static CHROMIUM: LazyLock<Mutex<HashMap<std::path::PathBuf, bool>>> = LazyLock::new(Mutex::default);
static WOKEN: LazyLock<Mutex<HashMap<u32, std::path::PathBuf>>> = LazyLock::new(Mutex::default);

pub fn is_chromium(process: u32) -> bool {
  let Some(file) = super::bundle::file_of(process) else {
    return false;
  };
  let Some(app) = super::bundle::around(&file) else {
    return false;
  };
  *lock(&CHROMIUM)
    .entry(app.to_path_buf())
    .or_insert_with(|| super::bundle::is_chromium(app))
}

/// `true` once for each program that runs.
pub fn is_new_to_us(process: u32) -> bool {
  let Some(file) = super::bundle::file_of(process) else {
    return false;
  };
  lock(&WOKEN).insert(process, file.clone()) != Some(file)
}
