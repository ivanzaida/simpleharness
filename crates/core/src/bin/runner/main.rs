#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::Path;
use std::process::ExitCode;

#[cfg(target_os = "macos")]
use simpleharness_core::process::path_of_shell::take_path_of_shell;
use simpleharness_core::work::{Means, program};

fn main() -> ExitCode {
  if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--decode-picture")) {
    return simpleharness_core::work::decode_picture();
  }
  #[cfg(windows)]
  if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new(simpleharness_core::update::AFTER_UPDATE)) {
    return simpleharness_core::update::after_update(std::env::args_os().skip(2));
  }
  let Some(folder) = std::env::args_os().skip(1).last() else {
    eprintln!(
      "The runner of simpleharness is started by its window. Give it the folder of its data to start it by hand."
    );
    return ExitCode::from(2);
  };
  // SAFETY: nothing has started a thread yet.
  #[cfg(target_os = "macos")]
  let path = unsafe { take_path_of_shell() }.map_err(|error| error.to_string());
  #[cfg(not(target_os = "macos"))]
  let path = Ok(());
  program::run(Path::new(&folder), Means::of_this_computer(), path)
}
