use std::path::Path;
use std::process::ExitCode;

#[cfg(target_os = "macos")]
use simpleharness_core::process::path_of_shell::take_path_of_shell;
use simpleharness_core::work::{Means, program};

fn main() -> ExitCode {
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
