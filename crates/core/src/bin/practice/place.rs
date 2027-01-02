use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::{alone, skills};

/// By this folder we know that the data are ours, so it is made before anything else.
const OURS: &str = "practice";
const DATABASE: &str = "simpleharness.db";
/// A runner that is just ending may still hold on to its data.
const PATIENCE: Duration = Duration::from_secs(5);

/// While one of it is there, no other runner to practise with works in the same folder.
#[derive(Clone)]
pub struct Place {
  data: PathBuf,
  _held: Arc<File>,
}

pub enum Opened {
  Ours(Place),
  Taken,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
  pub word: String,
  pub tokens: u64,
}

impl Place {
  pub fn home_in(data: &Path) -> PathBuf {
    data.join(OURS).join("home")
  }

  /// A folder that has a database and is not ours belongs to somebody, and nothing in it is touched.
  pub fn open(data: &Path) -> Result<Opened, String> {
    let failed = |error: io::Error| format!("{} cannot be used to practise in: {error}.", data.display());
    // Not `exists`, which is also false for what cannot be looked at now.
    let has = |name: &str| data.join(name).try_exists().map_err(failed);
    if has(DATABASE)? && !has(OURS)? {
      return Err(format!(
        "{} belongs to a runner with real agents, and nobody practises in there. Take another folder.",
        data.display()
      ));
    }
    fs::create_dir_all(data.join(OURS)).map_err(failed)?;
    let Some(held) = hold(&data.join(OURS).join("lock")).map_err(failed)? else {
      return Ok(Opened::Taken);
    };
    let place = Self {
      data: data.into(),
      _held: Arc::new(held),
    };
    let own = [place.browser(), place.signed_in(), place.sessions()];
    for folder in alone::folders(&place.home()).iter().chain(&own) {
      fs::create_dir_all(folder).map_err(failed)?;
    }
    place.make_outside().map_err(failed)?;
    skills::write(&place.home()).map_err(failed)?;
    Ok(Opened::Ours(place))
  }

  pub fn data(&self) -> &Path {
    &self.data
  }

  pub fn database(&self) -> PathBuf {
    self.data.join(DATABASE)
  }

  pub fn screen(&self) -> PathBuf {
    self.own("on-screen.txt")
  }

  fn own(&self, name: &str) -> PathBuf {
    self.data.join(OURS).join(name)
  }

  pub fn home(&self) -> PathBuf {
    Self::home_in(&self.data)
  }

  pub fn browser(&self) -> PathBuf {
    self.own("browser")
  }

  pub fn clock(&self) -> PathBuf {
    self.own("clock")
  }

  /// Put there by a test, for which the shell of the person is another one on each computer.
  pub fn has_played_shell(&self) -> bool {
    self.own("played-shell").exists()
  }

  fn signed_in(&self) -> PathBuf {
    self.own("signed-in")
  }

  fn sessions(&self) -> PathBuf {
    self.own("sessions")
  }

  /// Several, the last one at the end, if a runner was ended while it moved the servers. `None` only until the settings
  /// are complete: a file that cannot be read is an error, for without it the chats are removed.
  pub fn ports(&self) -> Result<Option<Vec<u16>>, String> {
    let file = self.own("port");
    let unknown = |why: &str| {
      let file = file.display();
      format!("{file} cannot be read: {why}. Whoever removes it begins anew, without the chats that are here.")
    };
    let text = match fs::read_to_string(&file) {
      Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
      read => read.map_err(|error| unknown(&error.to_string()))?,
    };
    let ports: Result<Vec<u16>, _> = text.split_whitespace().map(str::parse).collect();
    match ports {
      Ok(ports) if !ports.is_empty() => Ok(Some(ports)),
      _ => Err(unknown("there is no port in it")),
    }
  }

  pub fn keep_ports(&self, ports: &[u16]) -> io::Result<()> {
    let ports: Vec<_> = ports.iter().map(u16::to_string).collect();
    replace(&self.own("port"), &ports.join(" "))
  }

  /// Whoever tries the window can make this empty file and take it away.
  pub fn has_codex(&self) -> bool {
    self.own("codex").exists()
  }

  /// The id of an account is never given twice, so what is left of one that was removed counts for nobody.
  pub fn is_signed_in(&self, account: &str) -> bool {
    self.signed_in().join(account).exists()
  }

  pub fn sign_in(&self, account: &str) -> io::Result<()> {
    fs::write(self.signed_in().join(account), "")
  }

  pub fn remember(&self, session: &str, memory: &Memory) -> io::Result<()> {
    let memory = serde_json::to_string(memory)?;
    replace(&self.sessions().join(format!("{session}.json")), &memory)
  }

  pub fn recall(&self, session: &str) -> Option<Memory> {
    let memory = fs::read_to_string(self.sessions().join(format!("{session}.json"))).ok()?;
    serde_json::from_str(&memory).ok()
  }

  /// It cannot be among the data, for those nobody can trust.
  pub fn outside(&self) -> PathBuf {
    self.data.with_file_name("outside").join("timetable.md")
  }

  fn make_outside(&self) -> io::Result<()> {
    let file = self.outside();
    if let Some(folder) = file.parent() {
      fs::create_dir_all(folder)?;
    }
    let text = "# Winter timetable\n\n- A1 leaves the harbour at 07:40\n- A2 leaves the island at 08:15\n";
    fs::write(file, text)
  }
}

/// Our program can be ended at any moment, and then the file has either all of the new text or still the old one.
fn replace(file: &Path, text: &str) -> io::Result<()> {
  let new = file.with_extension("new");
  fs::write(&new, text)?;
  fs::rename(new, file)
}

/// Windows gives the file back when our program ends, however that happens.
fn hold(file: &Path) -> io::Result<Option<File>> {
  let file = File::create(file)?;
  let deadline = Instant::now() + PATIENCE;
  loop {
    match file.try_lock() {
      Ok(()) => return Ok(Some(file)),
      Err(TryLockError::WouldBlock) if Instant::now() < deadline => sleep(Duration::from_millis(50)),
      Err(TryLockError::WouldBlock) => return Ok(None),
      Err(TryLockError::Error(error)) => return Err(error),
    }
  }
}
