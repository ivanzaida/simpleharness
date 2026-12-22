//! A conversation, kept so that a later turn can go on with it.
//!
//! It is saved as it goes, and what is saved can be gone on with at every moment: each call has an answer from the
//! beginning, which only says that there is none yet. So nothing has to be repaired after a stop or a crash.

use std::collections::HashSet;
use std::mem;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::FutureExt;
use rusqlite::{OptionalExtension, params};

use super::message::Message;
use super::stream::{Call, Reply};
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

/// What the model reads for a call that was not over when its turn ended.
const UNANSWERED: &str = "The turn ended before this call was answered. It may have been done, in part or not at all. \
                          Look before you do it again.";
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
  kept: Option<Kept>,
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
        None => Ok(Self::with(vec![said], None)),
        Some(_) => Err(SessionError::Gone),
      };
    };
    let given: Option<i64> = id.map(str::parse).transpose().map_err(|_| SessionError::Gone)?;
    let (address, said) = (address.to_owned(), json(&said)?);
    // This writes before it reads, so that it comes after what a stopped turn has handed in and nobody waited for.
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
      let last = "SELECT number, message FROM api_message WHERE session = ? ORDER BY number DESC LIMIT 1";
      let last: Option<(i64, String)> = change
        .query_row(last, [id], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?;
      // The same again, with no answer to it yet, is another try after a failure.
      if last.as_ref().is_none_or(|(_, last)| *last != said) {
        let number = last.map_or(0, |(number, _)| number + 1);
        change.execute("INSERT INTO api_message VALUES (?, ?, ?)", params![id, number, said])?;
      }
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
    Ok(Self::with(messages, Some(kept)))
  }

  fn with(messages: Vec<Message>, kept: Option<Kept>) -> Self {
    Self {
      messages,
      coming: Reply::default(),
      kept,
    }
  }

  /// What a later turn calls it, if it is kept.
  pub fn id(&self) -> Option<String> {
    self.kept.as_ref().map(|kept| kept.id.to_string())
  }

  /// Saves what has come of an answer now and then, since the runner can crash while a long one is coming.
  pub async fn save_coming(&mut self) -> Result<(), StoreError> {
    let place = self.messages.len();
    if let Some(kept) = &mut self.kept
      && kept.saved.elapsed() >= SAVE_EVERY
      && let Some(message) = so_far(&self.coming)
    {
      kept.save(place, &[message]).await?;
      kept.saved = Instant::now();
    }
    Ok(())
  }

  /// The answer that was coming is whole. Gives its calls, which now have to be run.
  pub async fn take_coming(&mut self) -> Result<Vec<Call>, StoreError> {
    let Reply {
      text, reasoning, calls, ..
    } = mem::take(&mut self.coming);
    let mut calls: Vec<_> = calls.into_values().collect();
    if text.is_empty() && calls.is_empty() {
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
    }
    let mut messages = vec![Message::Model {
      text,
      reasoning,
      calls: calls.clone(),
    }];
    messages.extend(calls.iter().map(|call| Message::Tool {
      call: call.id.clone(),
      text: UNANSWERED.into(),
      images: Vec::new(),
    }));
    self.put(self.messages.len(), messages).await?;
    Ok(calls)
  }

  pub async fn answer(&mut self, id: &str, answer: &ToolAnswer) -> Result<(), StoreError> {
    let place = self
      .messages
      .iter()
      .rposition(|message| matches!(message, Message::Tool { call, .. } if call == id));
    let answer = Message::Tool {
      call: id.into(),
      text: answer.text.clone(),
      images: answer.images.clone(),
    };
    self.put(place.unwrap_or(self.messages.len()), vec![answer]).await
  }

  fn call_ids(&self) -> HashSet<String> {
    let calls = self.messages.iter().filter_map(|message| match message {
      Message::Model { calls, .. } => Some(calls),
      _ => None,
    });
    calls.flatten().map(|call| call.id.clone()).collect()
  }

  /// Puts these from `place` on, in place of what is there. They are saved all together or not at all.
  async fn put(&mut self, place: usize, messages: Vec<Message>) -> Result<(), StoreError> {
    if let Some(kept) = &self.kept {
      kept.save(place, &messages).await?;
    }
    let end = (place + messages.len()).min(self.messages.len());
    self.messages.splice(place..end, messages);
    Ok(())
  }
}

impl Drop for Session {
  /// The turn was stopped or has failed. What the model had said by then stays said.
  fn drop(&mut self) {
    if let (Some(kept), Some(message)) = (&self.kept, so_far(&self.coming)) {
      // The first step hands it to the thread that writes, and that does it whether anybody waits or not.
      let _ = kept.save(self.messages.len(), &[message]).now_or_never();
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
