use std::collections::HashSet;
use std::mem;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::FutureExt;
use rusqlite::{Transaction, params};
use serde_json::Value;

use super::both_ways;
use super::message::{Message, UNANSWERED};
use super::stream::{Call, Reply};
use crate::agent::CHAT_BEGINS;
use crate::halves;
use crate::hidden::Hidden;
use crate::secrets::Covers;
use crate::store::{Store, StoreError};
use crate::tools::ToolAnswer;

/// What one server has sent, such as its model's thinking, another one would refuse.
pub const TABLES: &str = "
  CREATE TABLE api_session (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    address TEXT NOT NULL
  ) STRICT;
  CREATE TABLE api_message (
    session INTEGER NOT NULL REFERENCES api_session (id) ON DELETE CASCADE,
    number INTEGER NOT NULL,
    message TEXT NOT NULL,
    PRIMARY KEY (session, number)
  ) STRICT;
";

const SAVE_EVERY: Duration = Duration::from_secs(1);

#[derive(Debug, thiserror::Error)]
pub enum SessionError {
  #[error("there is no such conversation")]
  Gone,
  #[error(transparent)]
  Store(#[from] StoreError),
}

pub struct Session {
  pub messages: Vec<Message>,
  pub untaken_mail: Vec<u64>,
  pub coming: Reply,
  /// The messages from here on are not saved: the API has not taken them yet.
  unsaved: usize,
  /// What is saved is another conversation than this, which takes its place as soon as the API has taken it.
  is_rewritten: bool,
  kept: Option<Kept>,
  untold: Option<String>,
  /// They are in no message any more, and must not come twice in a turn all the same.
  ids_summed_up: HashSet<String>,
  pub is_aside: bool,
}

struct Kept {
  store: Arc<Store>,
  id: i64,
  saved: Instant,
  covers: Option<Arc<Covers>>,
}

impl Session {
  pub async fn begin(
    store: Option<&Arc<Store>>,
    address: &str,
    id: Option<&str>,
    said: Vec<Message>,
    leaves_no_trace: bool,
    covers: Option<Arc<Covers>>,
  ) -> Result<Self, SessionError> {
    let Some(store) = store else {
      return match id {
        None => Ok(Self::with(Vec::new(), said, None)),
        Some(_) => Err(SessionError::Gone),
      };
    };
    let given: Option<i64> = id.map(str::parse).transpose().map_err(|_| SessionError::Gone)?;
    if given.is_none() && leaves_no_trace {
      return Ok(Self::with(Vec::new(), said, None));
    }
    let address = address.to_owned();
    // This goes through the thread that writes, also when it only looks, so that the reading below comes after what a
    // stopped turn has handed in and nobody waited for.
    let id = store.write(move |change| {
      let id = match given {
        None => {
          change.execute("INSERT INTO api_session (address) VALUES (?)", [address])?;
          change.last_insert_rowid()
        }
        Some(id) => {
          let mut here = change.prepare("SELECT 1 FROM api_session WHERE id = ? AND address = ?")?;
          if !here.exists(params![id, address])? {
            return Ok(None);
          }
          id
        }
      };
      Ok(Some(id))
    });
    let id = id.await?.ok_or(SessionError::Gone)?;
    let messages = store.read(move |look| {
      let mut messages = look.prepare("SELECT message FROM api_message WHERE session = ? ORDER BY number")?;
      let messages = messages.query_map([id], |row| row.get::<_, String>(0))?;
      let messages: Vec<_> = messages.collect::<Result<_, _>>()?;
      let read = messages.iter().map(|message| serde_json::from_str(message));
      Ok(read.collect::<Result<Vec<Message>, _>>())
    });
    let messages = messages.await?.map_err(|error| {
      tracing::error!(%error, session = id, "a conversation cannot be read");
      SessionError::Gone
    })?;
    let kept = Kept {
      store: store.clone(),
      id,
      saved: Instant::now(),
      covers,
    };
    Ok(Self::with(messages, said, (!leaves_no_trace).then_some(kept)))
  }

  fn with(mut messages: Vec<Message>, said: Vec<Message>, kept: Option<Kept>) -> Self {
    let unsaved = messages.len();
    messages.extend(said);
    Self {
      messages,
      untaken_mail: Vec::new(),
      coming: Reply::default(),
      unsaved,
      is_rewritten: false,
      untold: kept.as_ref().map(|kept| kept.id.to_string()),
      kept,
      ids_summed_up: HashSet::new(),
      is_aside: false,
    }
  }

  pub fn aside() -> Self {
    Self {
      messages: Vec::new(),
      untaken_mail: Vec::new(),
      coming: Reply::default(),
      unsaved: 0,
      is_rewritten: false,
      kept: None,
      untold: None,
      ids_summed_up: HashSet::new(),
      is_aside: true,
    }
  }

  /// `None` until what this turn began with is saved, and again after it was told once.
  pub fn news(&mut self) -> Option<String> {
    match self.unsaved < self.messages.len() {
      true => None,
      false => self.untold.take(),
    }
  }

  pub fn taken(&self) -> &[Message] {
    &self.messages[..self.unsaved]
  }

  pub fn put(&mut self, less: Vec<Message>) {
    self.messages = less;
    self.is_rewritten = true;
  }

  /// What the API has not taken yet stays unsaved, and unless it is to be kept `at_once` the summary does too.
  pub async fn shorten(&mut self, place: usize, summary: Message, at_once: bool) -> Result<(), StoreError> {
    let saved = self.unsaved.saturating_sub(place);
    self.ids_summed_up = self.call_ids();
    let (older, newest) = self.messages.split_at_mut(place);
    if let ([.., Message::Told { .. }], [Message::Told { text, .. }, ..]) = (older, newest) {
      text.insert_str(0, CHAT_BEGINS);
    }
    self.messages.splice(..place, [summary]);
    for message in &mut self.messages {
      // They count what is no longer there.
      if let Message::Model { tokens_so_far, .. } = message {
        *tokens_so_far = None;
      }
    }
    self.unsaved = saved + 1;
    // Other changes to it wait for the API as well.
    self.is_rewritten |= !at_once;
    match &self.kept {
      Some(kept) if !self.is_rewritten => {
        kept.knows_secrets().await;
        kept.replace(self.taken()).await
      }
      _ => Ok(()),
    }
  }

  /// Has to be called before a piece of the text is passed on. Before there is a text nothing is saved: the API could
  /// still refuse what the person says, and would then refuse every later request for it too.
  pub async fn save_coming(&mut self) -> Result<(), StoreError> {
    let long_ago = |kept: &Kept| kept.saved.elapsed() >= SAVE_EVERY;
    let is_new = self.is_rewritten || self.unsaved < self.messages.len();
    let due = is_new || self.kept.as_ref().is_some_and(long_ago);
    match due && !self.coming.text.is_empty() {
      true => self.save().await,
      false => Ok(()),
    }
  }

  pub async fn take_coming(&mut self) -> Result<Vec<Call>, StoreError> {
    let tokens_so_far = tokens_so_far(&self.coming);
    let Reply {
      text, reasoning, calls, ..
    } = mem::take(&mut self.coming);
    let mut calls: Vec<_> = calls.into_values().collect();
    if text.is_empty() && calls.is_empty() {
      self.save().await?;
      return Ok(calls);
    }
    let mut ids = self.call_ids();
    for call in &mut calls {
      // Some servers give no ids or begin again with every answer. DeepSeek refuses a request with an id twice.
      if call.id.is_empty() || ids.contains(&call.id) {
        call.id = (ids.len()..)
          .map(|n| format!("harness_{n}"))
          .find(|id| !ids.contains(id))
          .unwrap_or_default();
      }
      ids.insert(call.id.clone());
      if call.arguments.trim().is_empty() {
        call.arguments = "{}".into();
      }
      // The servers read the arguments when they get them back, and half an emoji is no JSON.
      if let Some(mended) = halves::mended(&call.arguments) {
        call.arguments = mended;
      }
    }
    self.messages.push(Message::Model {
      text,
      reasoning,
      calls: calls.clone(),
      tokens_so_far,
    });
    self.messages.extend(calls.iter().map(|call| Message::Tool {
      call: call.id.clone(),
      text: UNANSWERED.into(),
      images: Vec::new(),
    }));
    self.save().await?;
    Ok(calls)
  }

  pub async fn answer(&mut self, id: &str, answer: &ToolAnswer) -> Result<(), StoreError> {
    let of_call = |message: &Message| matches!(message, Message::Tool { call, .. } if call == id);
    let Some(place) = self.messages.iter().rposition(of_call) else {
      return Ok(());
    };
    self.messages[place] = Message::Tool {
      call: id.into(),
      text: answer.text.clone(),
      images: answer.images.clone(),
    };
    self.unsaved = self.unsaved.min(place);
    self.save().await
  }

  fn call_ids(&self) -> HashSet<String> {
    let calls = self.messages.iter().filter_map(|message| match message {
      Message::Model { calls, .. } => Some(calls),
      _ => None,
    });
    let ids = calls.flatten().map(|call| &call.id);
    ids.chain(&self.ids_summed_up).cloned().collect()
  }

  async fn save(&mut self) -> Result<(), StoreError> {
    if let Some(kept) = &self.kept {
      kept.knows_secrets().await;
    }
    self.save_at_once().await
  }

  async fn save_at_once(&mut self) -> Result<(), StoreError> {
    if let Some(kept) = &mut self.kept {
      let from = if self.is_rewritten { 0 } else { self.unsaved };
      let new = self.messages[from..].iter().cloned();
      let new: Vec<_> = new.chain(so_far(&self.coming)).collect();
      match self.is_rewritten {
        true => kept.replace(&new).await?,
        false => kept.save(from, &new).await?,
      }
      kept.saved = Instant::now();
    }
    self.is_rewritten = false;
    self.unsaved = self.messages.len();
    Ok(())
  }
}

impl Drop for Session {
  fn drop(&mut self) {
    // With a message of which nobody was told it would be given a second time.
    if !self.coming.text.is_empty() && self.untaken_mail.is_empty() {
      // The first step hands it to the thread that writes, and that does it whether anybody waits or not.
      let _ = self.save_at_once().now_or_never();
    }
  }
}

impl Kept {
  async fn knows_secrets(&self) {
    if let Some(covers) = &self.covers {
      covers.renew().await;
    }
  }

  fn json(&self, messages: &[Message]) -> Result<Vec<String>, StoreError> {
    let messages = messages.iter().cloned().map(|message| match &self.covers {
      Some(covers) => covered(message, covers.whole()),
      None => message,
    });
    let json = messages
      .map(|message| serde_json::to_string(&message))
      .collect::<Result<_, _>>();
    json.map_err(|error| StoreError::Failed(rusqlite::Error::ToSqlConversionFailure(error.into())))
  }

  async fn save(&self, place: usize, messages: &[Message]) -> Result<(), StoreError> {
    let (id, messages) = (self.id, self.json(messages)?);
    let save = self.store.write(move |change| put(change, id, place, &messages));
    save.await
  }

  async fn replace(&self, messages: &[Message]) -> Result<(), StoreError> {
    let (id, messages) = (self.id, self.json(messages)?);
    let replace = self.store.write(move |change| {
      change.execute("DELETE FROM api_message WHERE session = ?", [id])?;
      put(change, id, 0, &messages)
    });
    replace.await
  }
}

fn put(change: &Transaction, session: i64, place: usize, messages: &[String]) -> rusqlite::Result<()> {
  let mut put = change.prepare_cached(
    "INSERT INTO api_message VALUES (?, ?, ?)
     ON CONFLICT (session, number) DO UPDATE SET message = excluded.message",
  )?;
  for (number, message) in (place as i64..).zip(messages) {
    put.execute(params![session, number, message])?;
  }
  Ok(())
}

/// Without its calls: their arguments may be cut off, and none of them was run.
fn so_far(coming: &Reply) -> Option<Message> {
  (!coming.text.is_empty()).then(|| Message::Model {
    text: coming.text.clone(),
    reasoning: coming.reasoning.clone(),
    calls: Vec::new(),
    tokens_so_far: tokens_so_far(coming),
  })
}

/// Some servers send nothing but zeros.
fn tokens_so_far(coming: &Reply) -> Option<u64> {
  let usage = coming.usage.as_ref().filter(|usage| usage.input > 0);
  usage.map(both_ways)
}

/// What the person has said and what the app has told stays as it was sent.
fn covered(mut message: Message, hidden: &Hidden) -> Message {
  match &mut message {
    Message::Model {
      text, reasoning, calls, ..
    } => {
      *text = hidden.text_to_its_end(text);
      if let Some(reasoning) = reasoning {
        *reasoning = hidden.text_to_its_end(reasoning);
      }
      calls
        .iter_mut()
        .for_each(|call| cover_arguments(&mut call.arguments, hidden));
    }
    Message::Tool { text, .. } | Message::Summary { text, .. } => *text = hidden.text(mem::take(text)),
    Message::Person { .. } | Message::Told { .. } | Message::App { .. } => {}
  }
  message
}

fn cover_arguments(arguments: &mut String, hidden: &Hidden) {
  let Ok(given) = serde_json::from_str::<Value>(arguments) else {
    *arguments = hidden.text(mem::take(arguments));
    return;
  };
  let mut covered = given.clone();
  hidden.json(&mut covered);
  if covered != given {
    *arguments = covered.to_string();
  }
}
