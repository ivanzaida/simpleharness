#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::Path;
use std::process::ExitCode;

#[cfg(target_os = "macos")]
use simpleharness_core::process::path_of_shell::take_path_of_shell;
use simpleharness_core::storage;
use simpleharness_core::work::{Means, program};
use simpleharness_link::data_folder;

fn main() -> ExitCode {
  if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--decode-picture")) {
    return simpleharness_core::work::decode_picture();
  }
  if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new(simpleharness_link::data_folder::CHECKS)) {
    return simpleharness_core::store::checks(std::env::args_os().nth(2));
  }
  if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new(simpleharness_core::update::ERRANDS)) {
    return simpleharness_core::update::runs_errands(std::env::args_os().skip(2));
  }
  let given: Vec<_> = std::env::args_os().skip(1).collect();
  let Some(folder) = given.last() else {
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
  let home = given.windows(2).find(|pair| pair[0] == data_folder::HOME);
  let means = Means {
    storage: home.and_then(|pair| storage::Means::of_this_computer(pair[1].clone().into())),
    ..Means::of_this_computer()
  };
  program::run(Path::new(folder), means, path)
}
