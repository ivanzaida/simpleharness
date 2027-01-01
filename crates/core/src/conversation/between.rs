use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rusqlite::{Connection, Transaction, params};
use simpleharness_link::chat::ChatId;
use simpleharness_link::mail::{HeldFile, NotRead};
use tokio::sync::watch;

use super::ChatError;
use super::database::{json, sql};
use super::shared::since_1970;
use super::woken::chats;
use crate::store::Store;
use crate::tools::path::Together;

pub(crate) const TABLES: &str = "
  -- What two chats have written to each other. The one with the smaller number is the first.
  CREATE TABLE chat_pairs (
    one INTEGER NOT NULL REFERENCES chats ON DELETE CASCADE,
    other INTEGER NOT NULL REFERENCES chats ON DELETE CASCADE,
    -- Since the person has last said something about it.
    messages INTEGER NOT NULL,
    -- JSON: which of the two may write no more until the person writes there.
    stopped TEXT NOT NULL,
    PRIMARY KEY (one, other)
  ) STRICT;

  CREATE TABLE held_files (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    chat INTEGER NOT NULL REFERENCES chats ON DELETE CASCADE,
    -- Where it is, in capital letters if the disk takes them for the same.
    place TEXT NOT NULL,
    -- JSON: who holds it, why, and who was refused it.
    held TEXT NOT NULL
  ) STRICT;
";

pub const MOST_WITHOUT_A_WORD: u32 = 10;

type Two = (ChatId, ChatId);

fn two(one: ChatId, other: ChatId) -> Two {
  (one.min(other), one.max(other))
}

#[derive(Clone, Default)]
struct Pair {
  messages: u32,
  stopped: BTreeSet<ChatId>,
  is_all_allowed: bool,
  may_answer: BTreeSet<ChatId>,
}

#[derive(Clone)]
struct Holding {
  place: PathBuf,
  file: HeldFile,
}

#[derive(Default)]
struct State {
  pairs: BTreeMap<Two, Pair>,
  held: Vec<Holding>,
  not_read: Vec<NotRead>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
  /// The message counts from now on.
  Open,
  Enough,
  Stopped,
}

pub struct Between {
  store: Arc<Store>,
  state: Mutex<State>,
  held: watch::Sender<Vec<HeldFile>>,
  not_read: watch::Sender<Vec<NotRead>>,
  words: watch::Sender<()>,
  /// So that two chats never hold the same file.
  holding: tokio::sync::Mutex<()>,
}

pub struct ToHold {
  pub place: PathBuf,
  pub path: String,
}

impl Between {
  pub(super) async fn open(store: Arc<Store>) -> Result<Self, ChatError> {
    let state = store.read(find).await?;
    Ok(Self::with(store, state))
  }

  #[cfg(test)]
  pub(super) fn empty(store: Arc<Store>) -> Self {
    Self::with(store, State::default())
  }

  fn with(store: Arc<Store>, mut state: State) -> Self {
    let not_read = std::mem::take(&mut state.not_read);
    let held = shown(&state);
    Self {
      store,
      state: Mutex::new(state),
      held: watch::Sender::new(held),
      not_read: watch::Sender::new(not_read),
      words: watch::Sender::default(),
      holding: tokio::sync::Mutex::default(),
    }
  }

  fn state(&self) -> MutexGuard<'_, State> {
    self.state.lock().unwrap_or_else(PoisonError::into_inner)
  }

  pub async fn may_write(self: &Arc<Self>, from: ChatId, to: ChatId) -> Result<Gate, ChatError> {
    {
      let mut state = self.state();
      let pair = state.pairs.entry(two(from, to)).or_default();
      if pair.stopped.contains(&from) {
        return Ok(Gate::Stopped);
      }
      if pair.messages >= MOST_WITHOUT_A_WORD {
        return Ok(Gate::Enough);
      }
      pair.messages += 1;
    }
    self.save_pair(two(from, to)).await?;
    Ok(Gate::Open)
  }

  pub async fn was_not_sent(self: &Arc<Self>, from: ChatId, to: ChatId) -> Result<(), ChatError> {
    if let Some(pair) = self.state().pairs.get_mut(&two(from, to)) {
      pair.messages = pair.messages.saturating_sub(1);
    }
    self.save_pair(two(from, to)).await
  }

  /// Whether the first may write again, once the person has said so. A no counts for every call that waits, or a question would stay.
  pub async fn is_decided(&self, from: ChatId, to: ChatId) -> bool {
    let mut words = self.words.subscribe();
    let decided = || {
      let state = self.state();
      match state.pairs.get(&two(from, to)) {
        Some(pair) if pair.stopped.contains(&from) => Some(false),
        Some(pair) if pair.messages >= MOST_WITHOUT_A_WORD => None,
        _ => Some(true),
      }
    };
    loop {
      if let Some(may_write) = decided() {
        return may_write;
      }
      // It cannot fail: we hold the sender.
      let _ = words.changed().await;
    }
  }

  /// The one that the person has just allowed is the first after their word.
  pub async fn has_been_allowed(self: &Arc<Self>, from: ChatId, to: ChatId) -> Result<(), ChatError> {
    self.state().pairs.entry(two(from, to)).or_default().messages = 1;
    self.save_pair(two(from, to)).await
  }

  pub async fn go_on(self: &Arc<Self>, one: ChatId, other: ChatId, yes: bool) -> Result<(), ChatError> {
    {
      let mut state = self.state();
      let pair = state.pairs.entry(two(one, other)).or_default();
      match yes {
        true => (pair.messages, pair.stopped) = (0, BTreeSet::new()),
        false => pair.stopped = [one, other].into(),
      }
    }
    self.words.send_replace(());
    self.save_pair(two(one, other)).await
  }

  /// Without waiting, for the chat is locked meanwhile.
  pub fn hears_the_person(self: &Arc<Self>, chat: ChatId) {
    let mut changed = Vec::new();
    for (of, pair) in &mut self.state().pairs {
      if (of.0 == chat || of.1 == chat) && (pair.messages > 0 || pair.stopped.contains(&chat)) {
        pair.messages = 0;
        pair.stopped.remove(&chat);
        changed.push(*of);
      }
    }
    if !changed.is_empty() {
      self.words.send_replace(());
    }
    for of in changed {
      let between = self.clone();
      tokio::spawn(async move {
        if let Err(error) = between.save_pair(of).await {
          tracing::error!(%error, "that two chats may write to each other again is not saved");
        }
      });
    }
  }

  /// It is for one message only, so of two at once only the first gets it.
  pub fn takes_its_answer(&self, from: ChatId, to: ChatId) -> bool {
    let mut state = self.state();
    let pair = state.pairs.get_mut(&two(from, to));
    pair.is_some_and(|pair| pair.may_answer.remove(&from))
  }

  pub fn may_still_answer(&self, from: ChatId, to: ChatId) {
    if let Some(pair) = self.state().pairs.get_mut(&two(from, to)) {
      pair.may_answer.insert(from);
    }
  }

  pub fn is_all_allowed(&self, one: ChatId, other: ChatId) -> bool {
    let state = self.state();
    state
      .pairs
      .get(&two(one, other))
      .is_some_and(|pair| pair.is_all_allowed)
  }

  pub fn allows_all(&self, one: ChatId, other: ChatId) {
    self.state().pairs.entry(two(one, other)).or_default().is_all_allowed = true;
  }

  pub fn wrote(&self, from: ChatId, to: ChatId, with_its_answer: bool) {
    let mut state = self.state();
    let pair = state.pairs.entry(two(from, to)).or_default();
    if with_its_answer || pair.is_all_allowed {
      pair.may_answer.insert(to);
    }
  }

  async fn save_pair(self: &Arc<Self>, of: Two) -> Result<(), ChatError> {
    let between = self.clone();
    let save = move |change: &Transaction| {
      // What it is by now, for others can have been before this.
      let pair = between.state().pairs.get(&of).cloned().unwrap_or_default();
      // One of them can be deleted meanwhile.
      change.execute(
        "INSERT OR REPLACE INTO chat_pairs SELECT ?1, ?2, ?3, ?4
         WHERE (SELECT count(*) FROM chats WHERE id IN (?1, ?2)) = 2",
        params![sql(of.0), sql(of.1), pair.messages, json(&pair.stopped)?],
      )?;
      Ok(())
    };
    Ok(self.store.write(save).await?)
  }

  pub fn held(&self) -> watch::Receiver<Vec<HeldFile>> {
    self.held.subscribe()
  }

  pub fn not_read(&self) -> watch::Receiver<Vec<NotRead>> {
    self.not_read.subscribe()
  }

  pub(super) fn has_not_read(&self, chat: ChatId, all: Vec<NotRead>) {
    self.not_read.send_if_modified(|now| {
      let is_new = !now.iter().filter(|own| own.to == chat).eq(&all);
      if is_new {
        now.retain(|own| own.to != chat);
        now.extend(all);
      }
      is_new
    });
  }

  /// All of them or none.
  pub async fn hold(
    &self,
    chat: ChatId,
    project: &str,
    files: Vec<ToHold>,
    why: &str,
  ) -> Result<Result<(), HeldFile>, ChatError> {
    let _one_at_a_time = self.holding.lock().await;
    let mut new = Vec::new();
    {
      let state = self.state();
      for ToHold { place, path } in files {
        let place = Together::capital(&place);
        if new.iter().any(|new: &Holding| new.place == place) {
          continue;
        }
        match state.held.iter().find(|held| held.place == place) {
          Some(held) if held.file.chat != chat => return Ok(Err(held.file.clone())),
          held => new.push(Holding {
            place,
            file: HeldFile {
              id: held.map_or(0, |held| held.file.id),
              project: project.into(),
              path,
              chat,
              since: held.map_or_else(since_1970, |held| held.file.since),
              why: why.into(),
              refused: held.map(|held| held.file.refused.clone()).unwrap_or_default(),
            },
          }),
        }
      }
    }
    let write = move |change: &Transaction| {
      for Holding { place, file } in &mut new {
        if file.id == 0 {
          let add = "INSERT INTO held_files (chat, place, held) VALUES (?, ?, '')";
          change.execute(add, params![sql(file.chat), place.to_string_lossy()])?;
          file.id = change.last_insert_rowid().unsigned_abs();
        }
        save_file(change, file)?;
      }
      Ok(new)
    };
    let new = self.store.write(write).await?;
    self.change_held(|held| {
      held.retain(|before| new.iter().all(|new| new.file.id != before.file.id));
      held.extend(new);
      held.sort_by_key(|held| held.file.id);
    });
    Ok(Ok(()))
  }

  /// From then on this chat is told when the file is free.
  pub fn refuses(&self, chat: ChatId, place: &Path) -> Option<HeldFile> {
    if self.state().held.is_empty() {
      return None;
    }
    let place = Together::capital(place);
    let mut state = self.state();
    let held = state.held.iter_mut();
    let file = held
      .map(|held| (&held.place, &mut held.file))
      .find(|(its, file)| **its == place && file.chat != chat);
    let (_, file) = file?;
    if file.refused.contains(&chat) {
      return Some(file.clone());
    }
    file.refused.push(chat);
    let file = file.clone();
    self.held.send_replace(shown(&state));
    drop(state);
    let (store, saved) = (self.store.clone(), file.clone());
    // From the thread of a tool, which has no runtime of its own around it but that of the runner.
    if let Ok(runtime) = tokio::runtime::Handle::try_current() {
      runtime.spawn(async move {
        if let Err(error) = store.write(move |change| save_file(change, &saved)).await {
          tracing::error!(%error, "who was refused a held file is not saved");
        }
      });
    }
    Some(file)
  }

  pub async fn release(&self, which: impl Fn(&Path, &HeldFile) -> bool) -> Result<Vec<HeldFile>, ChatError> {
    let _one_at_a_time = self.holding.lock().await;
    let released: Vec<_> = {
      let state = self.state();
      let released = state.held.iter().filter(|held| which(&held.place, &held.file));
      released.map(|held| held.file.id).collect()
    };
    if released.is_empty() {
      return Ok(Vec::new());
    }
    let ids = released.clone();
    let remove = move |change: &Transaction| {
      for id in ids {
        change.execute("DELETE FROM held_files WHERE id = ?", [sql(id)])?;
      }
      Ok(())
    };
    self.store.write(remove).await?;
    let mut gone = Vec::new();
    self.change_held(|held| {
      let taken = held.extract_if(.., |held| released.contains(&held.file.id));
      gone = taken.map(|held| held.file).collect();
    });
    Ok(gone)
  }

  pub fn is_gone(&self, chat: ChatId) {
    self.state().pairs.retain(|of, _| of.0 != chat && of.1 != chat);
    self.not_read.send_if_modified(|now| {
      let before = now.len();
      now.retain(|own| own.from != chat && own.to != chat);
      now.len() != before
    });
    self.change_held(|held| {
      held.retain(|held| held.file.chat != chat);
      held
        .iter_mut()
        .for_each(|held| held.file.refused.retain(|refused| *refused != chat));
    });
  }

  fn change_held(&self, change: impl FnOnce(&mut Vec<Holding>)) {
    let mut state = self.state();
    change(&mut state.held);
    let shown = shown(&state);
    self.held.send_if_modified(|now| {
      let is_new = *now != shown;
      if is_new {
        *now = shown;
      }
      is_new
    });
  }
}

fn shown(state: &State) -> Vec<HeldFile> {
  state.held.iter().map(|held| held.file.clone()).collect()
}

fn save_file(change: &Transaction, file: &HeldFile) -> rusqlite::Result<()> {
  let save = "UPDATE held_files SET held = ? WHERE id = ?";
  change.execute(save, params![json(file)?, sql(file.id)])?;
  Ok(())
}

fn find(look: &Connection) -> rusqlite::Result<State> {
  let mut state = State {
    not_read: chats::not_read(look)?,
    ..State::default()
  };
  let mut pairs = look.prepare("SELECT one, other, messages, stopped FROM chat_pairs")?;
  let mut rows = pairs.query([])?;
  while let Some(row) = rows.next()? {
    let of = (
      row.get::<_, i64>(0)?.unsigned_abs(),
      row.get::<_, i64>(1)?.unsigned_abs(),
    );
    let pair = Pair {
      messages: row.get(2)?,
      stopped: serde_json::from_str(row.get_ref(3)?.as_str()?).unwrap_or_default(),
      ..Pair::default()
    };
    state.pairs.insert(of, pair);
  }
  let mut held = look.prepare("SELECT place, held FROM held_files ORDER BY id")?;
  let mut rows = held.query([])?;
  while let Some(row) = rows.next()? {
    let place = PathBuf::from(row.get::<_, String>(0)?);
    match serde_json::from_str(row.get_ref(1)?.as_str()?) {
      Ok(file) => state.held.push(Holding { place, file }),
      Err(error) => tracing::error!(%error, "a held file cannot be read and is free"),
    }
  }
  Ok(state)
}
