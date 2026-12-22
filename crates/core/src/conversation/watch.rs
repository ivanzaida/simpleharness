//! Following a chat.

use std::sync::Arc;

use simpleharness_link::chat::{Entry, Next};

use super::shared::Shared;
use super::{ChatError, database};

/// Follows a chat from some point on.
pub struct Watch {
  chat: Arc<Shared>,
  after: u64,
  /// The number came from outside, so the chat need not have been there.
  sure: bool,
}

enum Found {
  Here(Vec<Arc<Entry>>),
  InDatabase,
}

impl Watch {
  pub(super) fn new(chat: Arc<Shared>, after: u64) -> Self {
    Self {
      chat,
      after,
      sure: false,
    }
  }

  /// The next entries, as many as there are up to about a megabyte. If there is none it waits. Before the first ones it may
  /// say that some were lost. Dropping the future loses nothing. The error comes when the chat was deleted, or when the
  /// database cannot be read.
  pub async fn next(&mut self) -> Result<Next, ChatError> {
    if !self.sure {
      let point = self.point().await?;
      self.sure = true;
      if point != self.after {
        self.after = point;
        return Ok(Next::Back(point));
      }
    }
    loop {
      let after = self.after;
      let found = self.chat.until(|state| match state.after(after) {
        _ if state.gone => Some(Err(ChatError::Gone)),
        None => Some(Ok(Found::InDatabase)),
        Some(entries) if entries.is_empty() => None,
        Some(entries) => Some(Ok(Found::Here(entries))),
      });
      let entries: Vec<_> = match found.await? {
        Found::Here(entries) => {
          self.after = entries.last().map_or(after, |last| last.number);
          entries.iter().map(|entry| Entry::clone(entry)).collect()
        }
        Found::InDatabase => {
          let (chat, saved) = (self.chat.chat, self.chat.state().saved);
          let read = self.chat.store.read(move |look| database::after(look, chat, after));
          let (entries, reached) = read.await?;
          // If there was nothing, it was deleted a moment ago, and the next look says so.
          self.after = if reached == after { saved } else { reached };
          entries
        }
      };
      // All that was read may be of kinds that this version does not know.
      if !entries.is_empty() {
        return Ok(Next::Entries(entries));
      }
    }
  }

  /// Where this really goes on.
  async fn point(&self) -> Result<u64, ChatError> {
    let after = self.after;
    let point = {
      let state = self.chat.state();
      if state.gone {
        return Err(ChatError::Gone);
      }
      state.point(after)
    };
    match point {
      Some(point) => Ok(point),
      None => {
        let chat = self.chat.chat;
        let read = self.chat.store.read(move |look| database::point(look, chat, after));
        Ok(read.await?)
      }
    }
  }
}
