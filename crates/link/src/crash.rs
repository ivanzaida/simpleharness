#[cfg_attr(target_os = "macos", path = "crash/mac.rs")]
#[cfg_attr(windows, path = "crash/windows.rs")]
mod system;

use std::env::consts;
use std::fmt::Write;
use std::fs;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::fault::Program;

const FILE: &str = "crash.json";
const BEING_WRITTEN: &str = "crash.new.json";
/// In milliseconds. A panic that ends the program leaves a record of Windows as well, which says less.
const OF_THE_SAME: u64 = 60_000;

/// All that a report says. The person is shown each of these, so nothing is sent that is not here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Crash {
  /// Random, and new for each.
  pub number: String,
  pub program: String,
  pub version: String,
  pub arch: String,
  /// By which the PDB of the program is found.
  pub build: Option<String>,
  pub system: String,
  /// In milliseconds since 1970.
  pub when: u64,
  pub broke: Broke,
  /// The innermost first, counted from the beginning of our own program. What lies in another one is left out.
  pub way: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Broke {
  /// `core/src/work.rs:12`.
  At(String),
  Somewhere,
  EndedWith(String),
}

struct Standing {
  build: Option<String>,
  way: Vec<u32>,
}

/// Only the first one of a program: what breaks after it mostly does so because of it.
pub(crate) fn broke_here(folder: &Path, program: Program, place: Option<String>) -> io::Result<()> {
  static HAS_BROKEN: AtomicBool = AtomicBool::new(false);
  if HAS_BROKEN.swap(true, Ordering::Relaxed) && folder.join(FILE).exists() {
    return Ok(());
  }
  let Some(Standing { build, way }) = system::standing() else {
    return Ok(());
  };
  let broke = place.map_or(Broke::Somewhere, Broke::At);
  keep(folder, &Crash::of(program, SystemTime::now(), broke, build, way)?)
}

pub fn was_ended(folder: &Path, program: Program, when: SystemTime, code: &str) -> io::Result<()> {
  let ended = Crash::of(program, when, Broke::EndedWith(code.to_owned()), None, Vec::new())?;
  match find(folder)? {
    Some(kept) if kept.when + OF_THE_SAME >= ended.when => Ok(()),
    _ => keep(folder, &ended),
  }
}

pub fn find(folder: &Path) -> io::Result<Option<Crash>> {
  match fs::read(folder.join(FILE)) {
    Ok(bytes) => Ok(serde_json::from_slice(&bytes).ok()),
    Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
    Err(error) => Err(error),
  }
}

/// Unless another one has come meanwhile.
pub fn forget(folder: &Path, number: &str) -> io::Result<()> {
  match find(folder)? {
    Some(kept) if kept.number == number => fs::remove_file(folder.join(FILE)),
    _ => Ok(()),
  }
}

fn keep(folder: &Path, crash: &Crash) -> io::Result<()> {
  let written = folder.join(BEING_WRITTEN);
  fs::write(&written, serde_json::to_vec(crash)?)?;
  fs::rename(written, folder.join(FILE))
}

impl Crash {
  fn of(program: Program, when: SystemTime, broke: Broke, build: Option<String>, way: Vec<u32>) -> io::Result<Self> {
    let mut number = [0; 16];
    getrandom::fill(&mut number).map_err(io::Error::other)?;
    let when = when.duration_since(UNIX_EPOCH).map_err(io::Error::other)?.as_millis();
    Ok(Self {
      number: number.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
      }),
      program: program.name().to_owned(),
      version: env!("CARGO_PKG_VERSION").to_owned(),
      arch: consts::ARCH.to_owned(),
      build,
      system: system::name(),
      when: u64::try_from(when).map_err(io::Error::other)?,
      broke,
      way,
    })
  }
}

#[cfg(test)]
mod tests {
  use std::time::Duration;

  use super::*;

  #[test]
  fn crash_that_was_ended_does_not_take_the_place_of_the_panic_before_it() {
    let folder = tempfile::tempdir().unwrap();
    let now = SystemTime::now();
    let of = |when, broke| Crash::of(Program::Window, when, broke, None, vec![1]).unwrap();
    let panic = of(now, Broke::At("app/src/start.rs:1".into()));
    keep(folder.path(), &panic).unwrap();
    was_ended(
      folder.path(),
      Program::Window,
      now + Duration::from_secs(5),
      "0xc0000409",
    )
    .unwrap();
    assert_eq!(find(folder.path()).unwrap(), Some(panic));

    was_ended(
      folder.path(),
      Program::Window,
      now + Duration::from_secs(600),
      "0xc00000fd",
    )
    .unwrap();
    let ended = find(folder.path()).unwrap().unwrap();
    assert_eq!(ended.broke, Broke::EndedWith("0xc00000fd".into()));
  }

  #[test]
  fn crash_is_forgotten_only_by_its_own_number() {
    let folder = tempfile::tempdir().unwrap();
    was_ended(folder.path(), Program::Runner, SystemTime::now(), "0x1").unwrap();
    let kept = find(folder.path()).unwrap().unwrap();
    forget(folder.path(), "another").unwrap();
    assert!(find(folder.path()).unwrap().is_some());
    forget(folder.path(), &kept.number).unwrap();
    assert_eq!(find(folder.path()).unwrap(), None);
    forget(folder.path(), &kept.number).unwrap();
  }

  #[test]
  fn crash_file_that_is_no_crash_is_none() {
    let folder = tempfile::tempdir().unwrap();
    fs::write(folder.path().join(FILE), "{").unwrap();
    assert_eq!(find(folder.path()).unwrap(), None);
  }
}
