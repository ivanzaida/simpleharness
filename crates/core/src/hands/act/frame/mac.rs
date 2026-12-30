use std::ffi::c_int;
use std::mem::{self, MaybeUninit};
use std::path::Path;

use crate::hands::look::{dialogs_in_front_of, is_in, popups_front_first};
use crate::hands::mac::ax::{self, Value};
use crate::hands::mac::{bundle, known, server};
use crate::hands::window::process_of;
use crate::hands::{Handle, Point, Trouble};

pub const ABOVE_US: &str = "runs for another user of this Mac, and macOS lets nobody else into its windows";

/// Not while a dialog in front of it waits for its answer.
pub fn is_enabled(window: Handle) -> bool {
  dialogs_in_front_of(window).is_empty()
}

pub fn is_put_away(window: Handle) -> bool {
  !is_open(window)
}

pub fn is_open(window: Handle) -> bool {
  server::one(window).is_some_and(|window| window.is_shown)
}

pub fn show(window: Handle) {
  let Some(element) = known::element(window) else {
    return;
  };
  let no = Value::of_flag(false);
  if let Some(app) = ax::app(element.process()).filter(|app| app.flag("AXHidden") == Some(true)) {
    let _ = app.set("AXHidden", &no);
  }
  if element.flag("AXMinimized") == Some(true) {
    let _ = element.set("AXMinimized", &no);
  }
  known::has_come_back();
}

/// Such as the search, the notifications and whatever else of macOS lies over the windows for a moment.
pub fn leads_elsewhere(window: Handle) -> bool {
  bundle::file_of(process_of(window)).is_some_and(|file| bundle::is_of_the_system(&file))
}

pub fn is_on_a_screen(point: Point) -> bool {
  server::screens().iter().any(|screen| is_in(point, *screen))
}

/// From there apps are started and files are opened.
pub fn is_of_the_shell(_: Handle, process: u32) -> bool {
  let dock = Path::new("/System/Library/CoreServices/Dock.app");
  bundle::file_of(process).is_some_and(|file| bundle::is_finder(&file) || file.starts_with(dock))
}

/// What lies over the window comes to the front with it, and then that is the one in front.
pub fn goes_in_front(window: Handle) -> Handle {
  let is_one = |popup: &Handle| server::one(*popup).is_some_and(|popup| server::OF_APPS.contains(&popup.layer));
  popups_front_first(window).into_iter().find(is_one).unwrap_or(window)
}

pub fn is_above_us(window: Handle) -> Result<bool, Trouble> {
  let process = process_of(window);
  if process == 0 {
    return Err(Trouble::Closed);
  }
  // SAFETY: it only asks.
  let ours = unsafe { libc::geteuid() };
  Ok(owner_of(process).is_some_and(|owner| owner != ours))
}

fn owner_of(process: u32) -> Option<u32> {
  let mut about = MaybeUninit::<libc::proc_bsdinfo>::uninit();
  let size = mem::size_of::<libc::proc_bsdinfo>() as c_int;
  // SAFETY: the room is as large as is said, and only read once all of it was written.
  unsafe {
    let read = libc::proc_pidinfo(
      process as c_int,
      libc::PROC_PIDTBSDINFO,
      0,
      about.as_mut_ptr().cast(),
      size,
    );
    (read == size).then(|| about.assume_init().pbi_uid)
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn hands_know_for_whom_a_program_runs() {
    // SAFETY: it only asks.
    assert_eq!(owner_of(std::process::id()), Some(unsafe { libc::geteuid() }));
    assert_eq!(owner_of(u32::MAX >> 1), None);
    assert_eq!(is_above_us(Handle(0)), Err(Trouble::Closed));
  }
}
