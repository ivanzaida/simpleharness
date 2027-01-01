//! Only `windows.rs` and `mac.rs` know which system it is. `docs/terminal.md` says what each of them has to do.

#[cfg_attr(windows, path = "terminal/windows.rs")]
#[cfg_attr(not(windows), path = "terminal/mac.rs")]
mod system;

pub mod live;
pub mod screen;
mod transcript;

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io;
use std::path::PathBuf;

use simpleharness_link::terminal::{Running, Runs};
use simpleharness_link::told;
use simpleharness_link::told::Told;

pub use self::system::{Console, Ending, Held, end_left, is_possible, start};

#[derive(Clone)]
pub struct Shell {
  pub program: PathBuf,
  pub arguments: Vec<OsString>,
  /// As the person calls it.
  pub name: String,
}

pub struct Started {
  pub console: Console,
  pub shell: String,
  pub output: File,
  pub input: File,
  pub ending: Ending,
}

#[derive(Clone)]
pub struct Program {
  pub number: u32,
  /// `None` if it is not known, or if that one has ended.
  pub starter: Option<u32>,
  pub command: String,
  /// In milliseconds since 1970.
  pub since: u64,
  pub held: Held,
}

#[derive(Debug)]
pub enum StartError {
  FolderGone,
  Failed(Told),
  NotHere,
}

impl StartError {
  #[cfg_attr(not(windows), expect(dead_code, reason = "nothing is started there yet"))]
  fn of(shell: &Shell, why: &io::Error) -> Self {
    Self::Failed(told!("terminal.not_started", shell = &shell.name, why).whole())
  }
}

impl From<io::Error> for StartError {
  fn from(why: io::Error) -> Self {
    Self::Failed(told!("terminal.no_console", why = &why).whole())
  }
}

/// That of the person, without what is only for our own programs.
pub fn environment() -> Vec<(OsString, OsString)> {
  let is_ours = |name: &OsStr| {
    let name = name.to_string_lossy().to_uppercase();
    name.starts_with("SIMPLEHARNESS_")
  };
  let theirs = std::env::vars_os().filter(|(name, _)| !is_ours(name));
  let says_what_it_can = [("COLORTERM", "truecolor"), ("TERM_PROGRAM", "simpleharness")];
  let more = says_what_it_can.map(|(name, value)| (name.into(), value.into()));
  theirs.chain(more).collect()
}

/// Those that no other one here has started. The one that began first comes first.
fn counted(programs: &[Program]) -> Vec<&Program> {
  let is_there = |number: u32| programs.iter().any(|program| program.number == number);
  let counts = programs.iter().filter(|program| !program.starter.is_some_and(is_there));
  let mut counted: Vec<_> = counts.collect();
  counted.sort_by_key(|program| (program.since, program.number));
  counted
}

fn runs(programs: &[Program]) -> Runs {
  let counted = counted(programs);
  match counted.first() {
    None => Runs::Nothing,
    Some(first) => Runs::Programs(Running {
      command: first.command.clone(),
      programs: counted.len() as u32,
      since: first.since,
    }),
  }
}
