use std::sync::Arc;

use simpleharness_link::chat::{Entry, Next};

use super::shared::{Shared, ToldOfQueue};
use super::{ChatError, database};

pub struct Watch {
  chat: Arc<Shared>,
  after: u64,
  /// While it is false, `after` is only what somebody has said, and the chat need not have come so far.
  sure: bool,
  has_told: bool,
  newest_when_made: u64,
  went_back: u64,
  queue: Option<ToldOfQueue>,
}

enum Found {
  Here(Vec<Arc<Entry>>, Option<Box<ToldOfQueue>>),
  InDatabase,
  Back { to: u64, times: u64 },
}

impl Watch {
  pub(super) fn new(chat: Arc<Shared>, after: u64) -> Self {
    let (newest_when_made, went_back) = {
      let state = chat.state();
      (state.newest, state.went_back)
    };
    Self {
      chat,
      after,
      sure: false,
      has_told: false,
      newest_when_made,
      went_back,
      queue: None,
    }
  }

  /// If somebody goes back behind it, [`Self::next`] says so also if it has told nothing of that yet.
  pub fn newest_when_made(&self) -> u64 {
    self.newest_when_made
  }

  /// Dropping the future loses nothing. If it goes back first of all, and to before `after`, that is only about `after`: a
  /// second time then says the same of [`Self::newest_when_made`].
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
      let queue = self.queue.as_ref();
      let found = self
        .chat
        .until(|state| match (state.back_since(went_back), state.after(after)) {
          _ if state.gone => Some(Err(ChatError::Gone)),
          (Some(to), _) => Some(Ok(Found::Back {
            to,
            times: state.went_back,
          })),
          (None, None) => Some(Ok(Found::InDatabase)),
          (None, Some(entries)) => {
            let new = state.told_of_queue(queue);
            let is_news = !entries.is_empty() || new.as_ref().is_some_and(|new| new.is_news_after(queue));
            is_news.then_some(Ok(Found::Here(entries, new.map(Box::new))))
          }
        });
      let (entries, queue) = match found.await? {
        Found::Back { to, times } => {
          if self.has_told || to >= after {
            self.went_back = times;
          }
          (self.after, self.has_told) = (after.min(to), true);
          return Ok(Next::Back(to));
        }
        Found::Here(entries, queue) => {
          self.after = entries.last().map_or(after, |last| last.number);
          (copies(&entries), queue.map(|queue| *queue))
        }
        Found::InDatabase => {
          let (chat, saved) = (self.chat.chat, self.chat.state().saved);
          let read = self.chat.store.read(move |look| database::after(look, chat, after));
          let (mut entries, mut reached) = read.await?;
          let state = self.chat.state();
          if state.went_back != went_back {
            continue;
          }
          // If there was nothing, it was deleted a moment ago, and the next look says so.
          reached = if reached == after { saved } else { reached };
          let queue = match state.after(reached) {
            Some(rest) => {
              reached = rest.last().map_or(reached, |last| last.number);
              entries.extend(copies(&rest));
              state.told_of_queue(self.queue.as_ref())
            }
            None => self.queue.as_ref().map(|told| state.without_entered(told, reached)),
          };
          drop(state);
          self.after = reached;
          (entries, queue)
        }
      };
      // A connection can have broken off behind an entry and before a queue, so the first one comes with all.
      let told_up_to = if self.queue.is_some() { after } else { 0 };
      let entered = self.chat.state().queue.entered_between(told_up_to, self.after);
      // One that waited for no longer than a moment leaves the queue as it was told.
      let is_news = !entered.is_empty() || queue.as_ref().is_some_and(|new| new.is_news_after(self.queue.as_ref()));
      self.queue = queue.or(self.queue.take());
      self.has_told |= !entries.is_empty();
      if let Some(queue) = self.queue.as_ref().filter(|_| is_news) {
        return Ok(Next::Waiting {
          entered,
          more: false,
          entries,
          waiting: queue.waiting.clone(),
          takes_messages: queue.takes_messages,
          untold: queue.untold.clone(),
          planned: queue.planned.clone(),
          goal: queue.goal.clone().map(Box::new),
          suggestion: queue.suggestion.clone(),
        });
      }
      // All that was read may be of kinds that this version does not know.
      if !entries.is_empty() {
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

fn copies(entries: &[Arc<Entry>]) -> Vec<Entry> {
  entries.iter().map(|entry| Entry::clone(entry)).collect()
}
