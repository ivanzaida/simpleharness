//! What a panic leaves in the folder of the data, by the window and by the runner alike.

use std::env::consts;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::panic::Location;
use std::path::Path;

pub const FILE: &str = "faults.txt";
const MOST: u64 = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
  Window,
  Runner,
}

impl Program {
  fn name(self) -> &'static str {
    match self {
      Self::Window => "simpleharness",
      Self::Runner => "simpleharness-runner",
    }
  }
}

/// Without what the panic says, for that can quote anything.
pub fn report(folder: &Path, program: Program, location: Option<&Location>) -> io::Result<()> {
  let mut file = OpenOptions::new().append(true).create(true).open(folder.join(FILE))?;
  if file.metadata()?.len() >= MOST {
    return Ok(());
  }
  let place = location.map_or_else(|| "a place that is not known".into(), place);
  let (name, version) = (program.name(), env!("CARGO_PKG_VERSION"));
  let line = format!(
    "{name} {version}, {} {}: a fault in {place}\n",
    consts::OS,
    consts::ARCH
  );
  // In one piece, for the other program may write as well.
  file.write_all(line.as_bytes())
}

/// `core/src/work.rs:12`. What comes before that is a folder of whoever has built it.
pub fn place(location: &Location) -> String {
  let parts: Vec<_> = location.file().split(['\\', '/']).collect();
  let last = parts.len().saturating_sub(3);
  format!("{}:{}", parts[last..].join("/"), location.line())
}
