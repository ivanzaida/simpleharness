//! The runner: does the work, and lets windows look at it. Its last argument is the folder of its data.

use std::path::Path;
use std::process::ExitCode;

use simpleharness_core::work::{Means, program};

fn main() -> ExitCode {
  let Some(folder) = std::env::args_os().skip(1).last() else {
    eprintln!(
      "The runner of simpleharness is started by its window. Give it the folder of its data to start it by hand."
    );
    return ExitCode::from(2);
  };
  program::run(Path::new(&folder), Means::of_this_computer())
}
