use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::{fs, io};

use lurq::core::Signal;
use serde::{Deserialize, Serialize};
use simpleharness_link::chat::ChatId;
use simpleharness_link::settings::Theme;
use simpleharness_ui::signals::set;
use tokio::runtime::Handle;

pub const FILE: &str = "phone.json";

/// What stays on the iPhone, besides the keys and what the connection needs. Nothing that was said is in it.
#[derive(Clone)]
pub struct Kept(Arc<Inner>);

pub struct Inner {
  /// `None` follows the iPhone.
  pub theme: Signal<Option<Theme>>,
  pub asks_the_face: Signal<bool>,
  /// By the id of the computer.
  pub seen: Signal<BTreeMap<String, Seen>>,
  file: PathBuf,
  runtime: Handle,
  writes: Mutex<()>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Seen {
  /// Whatever was done before this iPhone came is no new answer.
  since: u64,
  looked_at: BTreeMap<ChatId, u64>,
}

impl Seen {
  pub fn is_new(&self, chat: ChatId, changed: u64) -> bool {
    let looked_at = self.looked_at.get(&chat).copied().unwrap_or_default();
    changed > self.since.max(looked_at)
  }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Said {
  theme: Option<Theme>,
  asks_the_face: bool,
  seen: BTreeMap<String, Seen>,
}

impl Default for Said {
  fn default() -> Self {
    Self {
      theme: None,
      asks_the_face: true,
      seen: BTreeMap::new(),
    }
  }
}

impl std::ops::Deref for Kept {
  type Target = Inner;

  fn deref(&self) -> &Inner {
    &self.0
  }
}

impl Kept {
  pub fn read(folder: &Path, runtime: Handle) -> Self {
    let file = folder.join(FILE);
    let said = read(&file).unwrap_or_else(|error| {
      tracing::warn!(%error, "what the iPhone has kept can't be read");
      Said::default()
    });
    Self(Arc::new(Inner {
      theme: Signal::new(said.theme),
      asks_the_face: Signal::new(said.asks_the_face),
      seen: Signal::new(said.seen),
      file,
      runtime,
      writes: Mutex::new(()),
    }))
  }

  pub fn shows_in(&self, theme: Option<Theme>) {
    set(&self.theme, theme);
    self.saves();
  }

  pub fn asks_the_face(&self, asks: bool) {
    set(&self.asks_the_face, asks);
    self.saves();
  }

  /// With all chats of that computer. Those that it has no more are forgotten.
  pub fn has(&self, computer: &str, chats: &BTreeMap<ChatId, u64>) {
    self.changes(computer, |seen| {
      let mut seen = seen.unwrap_or_else(|| Seen {
        since: chats.values().copied().max().unwrap_or_default(),
        ..Seen::default()
      });
      seen.looked_at.retain(|chat, _| chats.contains_key(chat));
      seen
    });
  }

  pub fn looks_at(&self, computer: &str, chat: ChatId, changed: u64) {
    self.changes(computer, |seen| {
      let mut seen = seen.unwrap_or_default();
      if seen.is_new(chat, changed) {
        seen.looked_at.insert(chat, changed);
      }
      seen
    });
  }

  fn changes(&self, computer: &str, how: impl Fn(Option<Seen>) -> Seen) {
    let changes = |seen: &BTreeMap<String, Seen>| {
      let before = seen.get(computer);
      before != Some(&how(before.cloned()))
    };
    if self.seen.with_untracked(changes) {
      self.seen.update(|seen| {
        let before = seen.remove(computer);
        seen.insert(computer.to_owned(), how(before));
      });
      self.saves();
    }
  }

  pub fn keeps_only(&self, computers: &BTreeSet<&str>) {
    let is_gone = |id: &String| !computers.contains(&**id);
    if self.seen.with_untracked(|seen| seen.keys().any(is_gone)) {
      self.seen.update(|seen| seen.retain(|id, _| !is_gone(id)));
      self.saves();
    }
  }

  fn saves(&self) {
    let own = self.0.clone();
    self.runtime.spawn_blocking(move || {
      // Whoever writes last writes what holds then.
      let _alone = own.writes.lock().unwrap_or_else(PoisonError::into_inner);
      if let Err(error) = own.write() {
        tracing::warn!(%error, "what the iPhone keeps can't be saved");
      }
    });
  }
}

impl Inner {
  fn write(&self) -> io::Result<()> {
    let said = Said {
      theme: self.theme.get_untracked(),
      asks_the_face: self.asks_the_face.get_untracked(),
      seen: self.seen.get_untracked(),
    };
    let beside = self.file.with_extension("new");
    fs::write(&beside, serde_json::to_vec(&said)?)?;
    fs::rename(beside, &self.file)
  }
}

fn read(file: &Path) -> io::Result<Said> {
  match fs::read(file) {
    Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
    Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Said::default()),
    Err(error) => Err(error),
  }
}
