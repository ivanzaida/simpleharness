//! A conversation, kept so that a later turn can go on with it.
//!
//! It is saved as it goes, and what is saved can be gone on with at every moment. Each call has an answer from the
//! beginning, which only says that there is none yet. What the person says is saved together with the first piece of the
//! answer to it: the API could refuse it, and would then refuse every later request for it too. The chat counts the same
//! way, and says a message again that nothing has come of. So nothing has to be repaired after a failure, a stop or a crash.

use std::collections::HashSet;
use std::mem;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::FutureExt;
use rusqlite::params;

use super::message::{Message, UNANSWERED};
use super::stream::{Call, Reply};
use crate::agent::halves;
use crate::store::{Store, StoreError};
use crate::tools::ToolAnswer;

/// A session belongs to the address of its API: what one server has sent, such as its model's thinking, another one
/// would refuse.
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

/// How often an answer is saved that is still coming.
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
  /// The answer that is being read, as far as it has come.
  pub coming: Reply,
  /// The messages from here on are not saved, or not as they are here.
  unsaved: usize,
  kept: Option<Kept>,
  /// Its name, until it was told.
  untold: Option<String>,
}

struct Kept {
  store: Arc<Store>,
  id: i64,
  /// When a part of `coming` was saved.
  saved: Instant,
}

impl Session {
  /// Goes on with a conversation, or begins one, with something the person says. Without a store it is over with the turn.
  pub async fn begin(
    store: Option<&Arc<Store>>,
    address: &str,
    id: Option<&str>,
    said: Message,
  ) -> Result<Self, SessionError> {
    let Some(store) = store else {
      return match id {
        None => Ok(Self::with(Vec::new(), said, None)),
        Some(_) => Err(SessionError::Gone),
      };
    };
    let given: Option<i64> = id.map(str::parse).transpose().map_err(|_| SessionError::Gone)?;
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
    };
    Ok(Self::with(messages, said, Some(kept)))
  }

  fn with(mut messages: Vec<Message>, said: Message, kept: Option<Kept>) -> Self {
    let unsaved = messages.len();
    messages.push(said);
    Self {
      messages,
      coming: Reply::default(),
      unsaved,
      untold: kept.as_ref().map(|kept| kept.id.to_string()),
      kept,
    }
  }

  /// What a later turn calls it. Said once, and only when what this turn began with is in it.
  pub fn news(&mut self) -> Option<String> {
    match self.unsaved < self.messages.len() {
      true => None,
      false => self.untold.take(),
    }
  }

  /// Puts another conversation in place of this one, which leaves something out, to see whether the API takes that. Until
  /// the model answers, it is not saved.
  pub fn put(&mut self, less: Vec<Message>) {
    let both = self.messages.iter().zip(&less);
    let same = both.take_while(|(now, then)| now == then).count();
    self.unsaved = self.unsaved.min(same);
    self.messages = less;
  }

  /// To be called with each piece of the text, before it is passed on, and with whatever else comes. Does nothing before
  /// there is a text. Then it saves the first piece, and from time to time all that has come, since the runner can crash
  /// while a long answer is coming.
  pub async fn save_coming(&mut self) -> Result<(), StoreError> {
    let long_ago = |kept: &Kept| kept.saved.elapsed() >= SAVE_EVERY;
    let due = self.unsaved < self.messages.len() || self.kept.as_ref().is_some_and(long_ago);
    match due && !self.coming.text.is_empty() {
      true => self.save().await,
      false => Ok(()),
    }
  }

  /// The answer that was coming is whole. Gives its calls, which now have to be run.
  pub async fn take_coming(&mut self) -> Result<Vec<Call>, StoreError> {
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
      // How some servers write a call without arguments.
      if call.arguments.trim().is_empty() {
        call.arguments = "{}".into();
      }
      // Half an emoji is no JSON for us, nor for the servers that read the arguments when they get them back.
      if let Some(mended) = halves::mended(&call.arguments) {
        call.arguments = mended;
      }
    }
    self.messages.push(Message::Model {
      text,
      reasoning,
      calls: calls.clone(),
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
    calls.flatten().map(|call| call.id.clone()).collect()
  }

  /// Saves what is new, and what has come of the answer to it: all together or not at all.
  async fn save(&mut self) -> Result<(), StoreError> {
    if let Some(kept) = &mut self.kept {
      let new = self.messages[self.unsaved..].iter().cloned();
      let new: Vec<_> = new.chain(so_far(&self.coming)).collect();
      kept.save(self.unsaved, &new).await?;
      kept.saved = Instant::now();
    }
    self.unsaved = self.messages.len();
    Ok(())
  }
}

impl Drop for Session {
  /// The turn was stopped or has failed. What the model had said by then stays said.
  fn drop(&mut self) {
    if !self.coming.text.is_empty() {
      // The first step hands it to the thread that writes, and that does it whether anybody waits or not.
      let _ = self.save().now_or_never();
    }
  }
}

impl Kept {
  async fn save(&self, place: usize, messages: &[Message]) -> Result<(), StoreError> {
    let messages: Vec<_> = messages.iter().map(json).collect::<Result<_, _>>()?;
    let id = self.id;
    let save = self.store.write(move |change| {
      let mut put = change.prepare_cached(
        "INSERT INTO api_message VALUES (?, ?, ?)
         ON CONFLICT (session, number) DO UPDATE SET message = excluded.message",
      )?;
      for (number, message) in (place as i64..).zip(&messages) {
        put.execute(params![id, number, message])?;
      }
      Ok(())
    });
    save.await
  }
}

/// An answer that is not whole, without its calls: their arguments may be cut off, and none of them was run.
fn so_far(coming: &Reply) -> Option<Message> {
  (!coming.text.is_empty()).then(|| Message::Model {
    text: coming.text.clone(),
    reasoning: coming.reasoning.clone(),
    calls: Vec::new(),
  })
}

fn json(message: &Message) -> Result<String, StoreError> {
  serde_json::to_string(message)
    .map_err(|error| StoreError::Failed(rusqlite::Error::ToSqlConversionFailure(error.into())))
}
