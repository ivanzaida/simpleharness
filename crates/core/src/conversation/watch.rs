use std::sync::Arc;

use simpleharness_link::chat::{Entry, Next};

use super::shared::Shared;
use super::{ChatError, database};

pub struct Watch {
  chat: Arc<Shared>,
  after: u64,
  /// While it is false, `after` is only what somebody has said, and the chat need not have come so far.
  sure: bool,
  has_told: bool,
  newest: u64,
  went_back: u64,
}

enum Found {
  Here(Vec<Arc<Entry>>),
  InDatabase,
  Back { to: u64, times: u64 },
}

impl Watch {
  pub(super) fn new(chat: Arc<Shared>, after: u64) -> Self {
    let (newest, went_back) = {
      let state = chat.state();
      (state.newest, state.went_back)
    };
    Self {
      chat,
      after,
      sure: false,
      has_told: false,
      newest,
      went_back,
    }
  }

  /// The number of the last entry when this was made. If somebody goes back behind it, [`Self::next`] says so, also if it
  /// has told nothing of that yet.
  pub fn newest(&self) -> u64 {
    self.newest
  }

  /// Dropping the future loses nothing. If it goes back first of all, and to before `after`, that is only about `after`: a
  /// second time then says that [`Self::newest`] is gone as well.
  pub async fn next(&mut self) -> Result<Next, ChatError> {
    if !self.sure {
      let point = self.point().await?;
      self.sure = true;
      if point != self.after {
        (self.after, self.has_told) = (point, true);
        return Ok(Next::Back(point));
      }
    }
    loop {
      let (after, went_back) = (self.after, self.went_back);
      let found = self
        .chat
        .until(|state| match (state.back_since(went_back), state.after(after)) {
          _ if state.gone => Some(Err(ChatError::Gone)),
          (Some(to), _) => Some(Ok(Found::Back {
            to,
            times: state.went_back,
          })),
          (None, None) => Some(Ok(Found::InDatabase)),
          (None, Some(entries)) if entries.is_empty() => None,
          (None, Some(entries)) => Some(Ok(Found::Here(entries))),
        });
      let entries: Vec<_> = match found.await? {
        Found::Back { to, times } => {
          if self.has_told || to >= after {
            self.went_back = times;
          }
          (self.after, self.has_told) = (after.min(to), true);
          return Ok(Next::Back(to));
        }
        Found::Here(entries) => {
          self.after = entries.last().map_or(after, |last| last.number);
          entries.iter().map(|entry| Entry::clone(entry)).collect()
        }
        Found::InDatabase => {
          let (chat, saved) = (self.chat.chat, self.chat.state().saved);
          let read = self.chat.store.read(move |look| database::after(look, chat, after));
          let (entries, reached) = read.await?;
          if self.chat.state().went_back != went_back {
            continue;
          }
          // If there was nothing, it was deleted a moment ago, and the next look says so.
          self.after = if reached == after { saved } else { reached };
          entries
        }
      };
      // All that was read may be of kinds that this version does not know.
      if !entries.is_empty() {
        self.has_told = true;
        return Ok(Next::Entries(entries));
      }
    }
  }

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
