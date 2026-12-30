use std::path::Path;

use super::Running;
use crate::hands::look::tree::common;
use crate::hands::mac::{ax, bundle, known, server};
use crate::hands::window::is_ours;
use crate::hands::{Handle, Program};

/// Menus and hints belong to a window of their app, and none of them is one of its windows.
const LEAST: i32 = 2;

pub fn app_if_usable(window: Handle) -> Option<Running> {
  running(server::one(window)?.process)
}

fn running(process: u32) -> Option<Running> {
  let file = bundle::file_of(bundle::works_for(process))?;
  let real = Path::new(&super::real_path(&file)).to_path_buf();
  if bundle::is_of_the_system(&real) {
    return None;
  }
  let program = bundle::around(&real).unwrap_or(&real).to_string_lossy().into_owned();
  Some(Running {
    program: Program::File(program),
    file: real.to_string_lossy().into_owned(),
  })
}

pub fn is_part_of_the_system(file: &Path) -> bool {
  bundle::is_of_the_system(file)
}

fn is_drawn(window: &server::Listed) -> bool {
  let has_a_layer = server::OF_APPS.contains(&window.layer) || [server::MENUS, server::HINTS].contains(&window.layer);
  let has_a_place = window.place.width >= LEAST && window.place.height >= LEAST;
  has_a_layer && has_a_place && window.is_shown && !window.can_be_seen_through && !is_ours(window)
}

fn drawn() -> Vec<server::Listed> {
  server::shown().into_iter().filter(is_drawn).collect()
}

pub fn on_the_screen() -> Vec<Handle> {
  let mut found: Vec<_> = drawn().into_iter().map(|window| window.handle).collect();
  found.extend(known::put_away(|process| running(process).is_some()));
  found
}

pub fn can_be_seen(window: Handle) -> bool {
  server::one(window).is_some_and(|about| is_drawn(&about) || !about.is_shown && known::is_put_away(window))
}

/// The window server tells it of none. Those of programs that only draw over others stand in higher layers.
pub fn click_goes_through(_: Handle) -> bool {
  false
}

pub fn title(window: Handle) -> String {
  let said = server::one(window)
    .map(|window| window.title)
    .filter(|title| !title.is_empty());
  let asked = || known::element(window)?.text("AXTitle");
  said.or_else(asked).unwrap_or_default()
}

/// Places are counted in points here, which are the same size on each screen.
pub fn scale_of_its_monitor(_: Handle) -> f32 {
  1.0
}

pub fn is_all_on_the_screen(window: Handle) -> bool {
  let Some(place) = server::one(window).map(|window| window.place) else {
    return false;
  };
  server::screens()
    .iter()
    .any(|screen| common(place, *screen) == Some(place))
}

/// A sheet, a menu, a list or a hint: windows of the same app that it does not count among its own. macOS does not say to which
/// window one belongs, so it is the nearest behind it.
pub fn popups_front_first(window: Handle) -> Vec<Handle> {
  let all = drawn();
  let Some(at) = all.iter().position(|other| other.handle == window) else {
    return Vec::new();
  };
  if !known::is_a_window(&all[at]) {
    return Vec::new();
  }
  let process = bundle::works_for(all[at].process);
  let is_of_it = |other: &server::Listed| bundle::works_for(other.process) == process;
  let mut found = Vec::new();
  for other in all[..at].iter().rev().filter(|other| is_of_it(other)) {
    if known::is_a_window(other) {
      // Whatever is in front of this one belongs to it.
      break;
    }
    found.push(other.handle);
  }
  found.reverse();
  found
}

/// The window waits for these. They need not be of the same app.
pub fn dialogs_before(window: Handle) -> Vec<Handle> {
  let Some(process) = server::one(window).map(|window| window.process) else {
    return Vec::new();
  };
  let mut found = drawn();
  found.retain(|other| other.process == process && server::OF_APPS.contains(&other.layer));
  if found.len() < 2 {
    return Vec::new();
  }
  let is_modal =
    |window: &server::Listed| known::element_of(window).is_some_and(|element| element.flag("AXModal") == Some(true));
  if found.iter().any(|own| own.handle == window && is_modal(own)) {
    return Vec::new();
  }
  found.retain(|other| other.handle != window && is_modal(other));
  found.into_iter().map(|window| window.handle).collect()
}

pub fn is_dropped_list(_: Handle) -> bool {
  false
}

/// Chrome, VS Code and their like make the controls of a page only once somebody asks for them, and answer before that.
pub fn makes_its_controls_late(window: Handle) -> bool {
  let Some(process) = server::one(window).map(|window| window.process) else {
    return false;
  };
  if !known::is_chromium(process) {
    return false;
  }
  wake(process);
  true
}

fn wake(process: u32) {
  let Some(app) = ax::app(process).filter(|_| known::is_new_to_us(process)) else {
    return;
  };
  let yes = ax::Value::of_flag(true);
  // Only those of Electron know the first one, and the second also has Chrome change how its window moves.
  if app.set("AXManualAccessibility", &yes).is_err() {
    let _ = app.set("AXEnhancedUserInterface", &yes);
  }
}
