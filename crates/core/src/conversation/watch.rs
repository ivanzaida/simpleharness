//! Following a chat.

use std::sync::Arc;

use simpleharness_link::chat::Entry;

use super::shared::Shared;
use super::{ChatError, database};

/// Follows a chat from some point on.
pub struct Watch {
  chat: Arc<Shared>,
  after: u64,
}

enum Next {
  Here(Vec<Arc<Entry>>),
  InDatabase,
}

impl Watch {
  pub(super) fn new(chat: Arc<Shared>, after: u64) -> Self {
    Self { chat, after }
  }

  /// The next entries, at least one, and as many as there are up to about a megabyte. If there is none it waits. Dropping
  /// the future loses nothing. The error comes when the chat was deleted, or when the database cannot be read.
  pub async fn next(&mut self) -> Result<Vec<Entry>, ChatError> {
    loop {
      let after = self.after;
      let next = self.chat.until(|state| match state.after(after) {
        _ if state.gone => Some(Err(ChatError::Gone)),
        None => Some(Ok(Next::InDatabase)),
        Some(entries) if entries.is_empty() => None,
        Some(entries) => Some(Ok(Next::Here(entries))),
      });
      let entries: Vec<_> = match next.await? {
        Next::Here(entries) => {
          self.after = entries.last().map_or(after, |last| last.number);
          entries.iter().map(|entry| Entry::clone(entry)).collect()
        }
        Next::InDatabase => {
          let (chat, saved) = (self.chat.chat, self.chat.state().saved);
          let (entries, reached) = self
            .chat
            .store
            .read(move |look| database::after(look, chat, after))
            .await?;
          // If there was nothing, it was deleted a moment ago, and the next look says so.
          self.after = if reached == after { saved } else { reached };
          entries
        }
      };
      // All that was read may be of kinds that this version does not know.
      if !entries.is_empty() {
        return Ok(entries);
      }
    }
  }
}
