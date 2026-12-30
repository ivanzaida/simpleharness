use std::path::Path;

use super::super::window::{self, place_in_sight};
use super::super::{App, Handle, Program, Window};
use crate::tools::path::plain;

#[cfg_attr(windows, path = "whose/windows.rs")]
#[cfg_attr(target_os = "macos", path = "whose/mac.rs")]
mod system;

pub use system::*;
use system::{can_be_seen, click_goes_through, on_the_screen};

pub fn is_same(one: &Program, other: &Program) -> bool {
  match (one, other) {
    (Program::File(one), Program::File(other)) => same_text(one, other),
    (Program::AppId(one), Program::AppId(other)) => same_text(one, other),
    _ => false,
  }
}

fn same_text(one: &str, other: &str) -> bool {
  one == other || one.to_lowercase() == other.to_lowercase()
}

/// As Windows spells it, so that the same file has one name.
pub fn real_path(path: &Path) -> String {
  path.canonicalize().map_or_else(|_| plain(path), |path| plain(&path))
}

pub struct Running {
  pub program: Program,
  /// Of a packaged app too.
  pub file: String,
}

pub fn is_of(app: &App, window: Handle) -> bool {
  app_if_usable(window).is_some_and(|found| is_same(&found.program, &app.program))
}

pub fn running_front_first() -> Vec<Running> {
  let mut found: Vec<Running> = Vec::new();
  for window in on_the_screen()
    .into_iter()
    .filter(|window| !click_goes_through(*window))
  {
    let new = app_if_usable(window).filter(|new| !found.iter().any(|known| is_same(&known.program, &new.program)));
    found.extend(new);
  }
  found
}

/// What is attached to another window comes last, for a look at that one has it too.
pub fn windows(app: &App) -> Vec<Window> {
  let front = window::front();
  let mut found = on_the_screen();
  found.retain(|window| !click_goes_through(*window) && is_of(app, *window));
  let attached: Vec<Handle> = found.iter().flat_map(|window| popups_front_first(*window)).collect();
  found.sort_by_key(|window| (attached.contains(window), Some(*window) != front));
  found.into_iter().map(|handle| window(handle, app)).collect()
}

pub fn window_of(app: &App, handle: Handle) -> Option<Window> {
  let is_there =
    can_be_seen(handle) && !window::shows_an_agent(handle) && !click_goes_through(handle) && is_of(app, handle);
  is_there.then(|| window(handle, app))
}

pub fn window(handle: Handle, app: &App) -> Window {
  Window {
    handle,
    app: app.clone(),
    title: title(handle),
    place: place_in_sight(handle),
    scale: scale_of_its_monitor(handle),
    minimized: window::is_minimized(handle),
  }
}
