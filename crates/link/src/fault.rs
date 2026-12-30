use std::env::consts;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::panic::Location;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use jiff::Timestamp;

use crate::crash;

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
  pub(crate) fn name(self) -> &'static str {
    match self {
      Self::Window => "simpleharness",
      Self::Runner => "simpleharness-runner",
    }
  }
}

/// Without what the panic says, for that can quote anything.
pub fn report(folder: &Path, program: Program, location: Option<&Location>) -> io::Result<()> {
  let place = location.map(place);
  let said = place.as_deref().unwrap_or("a place that is not known");
  let line = write(folder, SystemTime::now(), program, &format!("a fault in {said}"));
  line.and(crash::broke_here(folder, program, place))
}

/// `what` may have no words of the person.
pub fn write(folder: &Path, when: SystemTime, program: Program, what: &str) -> io::Result<()> {
  let file = folder.join(FILE);
  if fs::metadata(&file).is_ok_and(|file| file.len() >= MOST) {
    fs::rename(&file, folder.join(OLDER))?;
  }
  let mut file = OpenOptions::new().append(true).create(true).open(file)?;
  let when = Timestamp::try_from(when).map_err(io::Error::other)?;
  let (name, version) = (program.name(), env!("CARGO_PKG_VERSION"));
  let line = format!("{when:.3} {name} {version}, {} {}: {what}\n", consts::OS, consts::ARCH);
  // In one piece, for the other program may write as well.
  file.write_all(line.as_bytes())
}

#[derive(Clone, Debug)]
pub struct Unseen {
  folder: PathBuf,
  last: String,
}

impl Unseen {
  pub fn find(folder: &Path) -> io::Result<Option<Self>> {
    let text = match fs::read(folder.join(FILE)) {
      Ok(text) => text,
      Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
      Err(error) => return Err(error),
    };
    let text = String::from_utf8_lossy(&text);
    let last = text.lines().rfind(|line| !line.is_empty());
    let seen = fs::read_to_string(folder.join(SEEN)).ok();
    Ok(last.filter(|last| seen.as_deref() != Some(last)).map(|last| Self {
      folder: folder.into(),
      last: last.into(),
    }))
  }

  /// What was reported since it was found stays unseen.
  pub fn mark_seen(&self) -> io::Result<()> {
    fs::write(self.folder.join(SEEN), &self.last)
  }
}

/// `core/src/work.rs:12`. What comes before that is a folder of whoever has built it.
pub fn place(location: &Location) -> String {
  let parts: Vec<_> = location.file().split(['\\', '/']).collect();
  let last = parts.len().saturating_sub(3);
  format!("{}:{}", parts[last..].join("/"), location.line())
}
