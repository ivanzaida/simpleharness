//! What the practice has on the disk: a folder of its own among the data of the runner, and one beside that.

use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::alone;

/// By this folder we know that the data are ours. It is made before anything else.
const OURS: &str = "practice";
const DATABASE: &str = "simpleharness.db";
/// How long a runner that is just ending may still hold on to its data.
const PATIENCE: Duration = Duration::from_secs(5);

/// The data folder of this runner. While one of it is there, no other runner to practise with works in the same one.
#[derive(Clone)]
pub struct Place {
  data: PathBuf,
  _held: Arc<File>,
}

pub enum Opened {
  Ours(Place),
  /// Another runner to practise with is there.
  Taken,
}

/// What an agent knows of a conversation of its own, beside what stands in the chat.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
  /// What it was last asked to do.
  pub word: String,
  /// How many tokens the conversation has.
  pub tokens: u64,
}

impl Place {
  /// The folder that stands in for that of the user, by the data folder alone.
  pub fn home_in(data: &Path) -> PathBuf {
    data.join(OURS).join("home")
  }

  /// Takes a data folder that is empty or was ours before. One that has a database and is not ours belongs to somebody, and
  /// nothing in it is touched. The error is a whole sentence.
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
    Ok(Opened::Ours(place))
  }

  pub fn data(&self) -> &Path {
    &self.data
  }

  pub fn database(&self) -> PathBuf {
    self.data.join(DATABASE)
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

  fn signed_in(&self) -> PathBuf {
    self.own("signed-in")
  }

  fn sessions(&self) -> PathBuf {
    self.own("sessions")
  }

  /// The ports at which the settings may have the servers of the site, the last one it had at the end. There are several if a
  /// runner was ended while it moved them. `None` until the settings are complete, and only then: a file that is there and
  /// cannot be read is an error, for without it the chats are removed. The error is a whole sentence.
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

  /// Without this empty file Codex is not installed. Whoever tries the window can make it and take it away.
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

  /// `None` if there is no such conversation.
  pub fn recall(&self, session: &str) -> Option<Memory> {
    let memory = fs::read_to_string(self.sessions().join(format!("{session}.json"))).ok()?;
    serde_json::from_str(&memory).ok()
  }

  /// A file that lies outside of every project. It cannot be among the data, for those nobody can trust.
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

/// Keeps a file for us, or gives nothing if somebody has it for longer than [`PATIENCE`]. Windows gives it back when our
/// program ends, however that happens.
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
