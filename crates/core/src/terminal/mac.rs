use std::ffi::OsString;
use std::io;
use std::path::Path;

use simpleharness_link::terminal::Size;

use super::{Program, Shell, StartError, Started};

pub fn is_possible() -> bool {
  false
}

pub struct Console;

pub struct Ending;

impl Ending {
  pub fn wait(self) -> Option<i32> {
    None
  }
}

#[derive(Clone)]
pub struct Held;

impl Held {
  pub fn code(&self) -> Option<i32> {
    None
  }
}

pub fn start(
  _shell: Option<Shell>,
  _folder: &Path,
  _environment: &[(OsString, OsString)],
  _size: Size,
) -> Result<Started, StartError> {
  Err(StartError::NotHere)
}

impl Console {
  pub fn resize(&self, _size: Size) -> io::Result<bool> {
    Ok(false)
  }

  pub fn running(&self) -> io::Result<Vec<Program>> {
    Err(io::ErrorKind::Unsupported.into())
  }

  pub fn end(&self) -> Result<(), Vec<Program>> {
    Ok(())
  }
}

/// There is none that could have left anything.
pub fn end_left(_number: u32, _since: u64) -> bool {
  true
}
