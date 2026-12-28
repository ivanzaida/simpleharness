use std::env::consts;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::panic::Location;
use std::path::{Path, PathBuf};

pub const FILE: &str = "faults.txt";
const OLDER: &str = "faults.old.txt";
const SEEN: &str = "faults.seen";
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
  let place = location.map_or_else(|| "a place that is not known".into(), place);
  write(folder, program, &format!("a fault in {place}"))
}

/// `what` may have no words of the person.
pub fn write(folder: &Path, program: Program, what: &str) -> io::Result<()> {
  let file = folder.join(FILE);
  if length(&file)? >= MOST {
    fs::rename(&file, folder.join(OLDER))?;
  }
  let mut file = OpenOptions::new().append(true).create(true).open(file)?;
  let (name, version) = (program.name(), env!("CARGO_PKG_VERSION"));
  let line = format!("{name} {version}, {} {}: {what}\n", consts::OS, consts::ARCH);
  // In one piece, for the other program may write as well.
  file.write_all(line.as_bytes())
}

#[derive(Clone, Debug)]
pub struct Unseen {
  folder: PathBuf,
  length: u64,
}

impl Unseen {
  pub fn find(folder: &Path) -> io::Result<Option<Self>> {
    let length = length(&folder.join(FILE))?;
    let seen = fs::read_to_string(folder.join(SEEN)).ok();
    let is_seen = seen.and_then(|seen| seen.trim().parse().ok()) == Some(length);
    Ok((length > 0 && !is_seen).then(|| Self {
      folder: folder.into(),
      length,
    }))
  }

  /// What was reported since it was found stays unseen.
  pub fn mark_seen(&self) -> io::Result<()> {
    fs::write(self.folder.join(SEEN), self.length.to_string())
  }
}

fn length(file: &Path) -> io::Result<u64> {
  match fs::metadata(file) {
    Ok(file) => Ok(file.len()),
    Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(0),
    Err(error) => Err(error),
  }
}

/// `core/src/work.rs:12`. What comes before that is a folder of whoever has built it.
pub fn place(location: &Location) -> String {
  let parts: Vec<_> = location.file().split(['\\', '/']).collect();
  let last = parts.len().saturating_sub(3);
  format!("{}:{}", parts[last..].join("/"), location.line())
}
