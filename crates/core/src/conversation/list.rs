//! The list of all chats, for whoever shows it.
//!
//! What stands in it is in the database, but for what goes on in a chat now. That is known here, and so is how a turn
//! ended, which the database gets a moment later: nobody is told that a chat has become quiet without how. Here is also a
//! count of the changes: each chat has the number of its last one. So whoever follows the list asks for what is newer than
//! what they have. However slow they are, nothing piles up, and what they get is always as it is at that moment.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rusqlite::Transaction;
use simpleharness_link::chat::{ChatId, Listed, Now, Outcome};
use tokio::sync::watch;

use super::{ChatError, database};
use crate::store::{Store, StoreError};

pub(super) struct List {
  pub store: Arc<Store>,
  /// Of the chats in which something has changed since the runner started. In all others nothing goes on.
  marks: Mutex<HashMap<ChatId, Mark>>,
  /// The number of the last change. It only grows while `marks` is held.
  newest: watch::Sender<u64>,
}

#[derive(Default)]
struct Mark {
  changed: u64,
  now: Now,
  /// `None` if the database says it.
  ended: Option<Outcome>,
}

impl List {
  pub fn new(store: Arc<Store>) -> Self {
    Self {
      store,
      marks: Mutex::default(),
      newest: watch::Sender::new(0),
    }
  }

  /// Changes the row of a chat, and then tells everybody. `work` gives its number, or `None` if there is no such chat.
  pub async fn write(
    self: &Arc<Self>,
    work: impl FnOnce(&Transaction) -> rusqlite::Result<Option<ChatId>> + Send + 'static,
  ) -> Result<ChatId, ChatError> {
    let list = self.clone();
    let told = async move {
      let chat = list.store.write(work).await?.ok_or(ChatError::Gone)?;
      list.mark(chat);
      Ok(chat)
    };
    to_its_end(told).await
  }

  /// Something in the row of this chat is new, and in the database already.
  pub fn mark(&self, chat: ChatId) {
    self.change(chat, |_| ());
  }

  /// What goes on in this chat, and how its last turn ended.
  pub fn set_now(&self, chat: ChatId, now: Now, ended: Option<Outcome>) {
    self.change(chat, |mark| (mark.now, mark.ended) = (now, ended));
  }

  fn change(&self, chat: ChatId, work: impl FnOnce(&mut Mark)) {
    let mut marks = self.marks();
    let mark = marks.entry(chat).or_default();
    work(mark);
    self.newest.send_modify(|newest| {
      *newest += 1;
      mark.changed = *newest;
    });
  }

  pub async fn read(&self, project: Option<String>) -> Result<Vec<Listed>, ChatError> {
    let read = self.store.read(move |look| database::list(look, project.as_deref()));
    let mut chats = read.await?;
    self.add_now(&mut chats);
    Ok(chats)
  }

  pub async fn listed(&self, id: ChatId) -> Result<Listed, ChatError> {
    let read = self.store.read(move |look| database::listed(look, id));
    let mut chat = read.await?.ok_or(ChatError::Gone)?;
    self.add_now([&mut chat]);
    Ok(chat)
  }

  pub async fn watch(self: &Arc<Self>) -> Result<(Vec<Listed>, ListWatch), ChatError> {
    let newest = self.newest.subscribe();
    // Before the list is read. So whatever is not in it is told later.
    let seen = *newest.borrow();
    let chats = self.read(None).await?;
    let list = self.clone();
    Ok((chats, ListWatch { list, newest, seen }))
  }

  fn add_now<'a>(&self, chats: impl IntoIterator<Item = &'a mut Listed>) {
    let marks = self.marks();
    for chat in chats {
      if let Some(mark) = marks.get(&chat.id) {
        chat.now = mark.now;
        chat.ended = mark.ended.or(chat.ended);
      }
    }
  }

  fn marks(&self) -> MutexGuard<'_, HashMap<ChatId, Mark>> {
    self.marks.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListNews {
  /// This one is new, or something about it is. So it is now: what it was in between is not told.
  Chat(Listed),
  /// It was deleted. It can be one that was never told of.
  Gone(ChatId),
}

/// Follows the list of all chats.
pub struct ListWatch {
  list: Arc<List>,
  newest: watch::Receiver<u64>,
  /// The number of the last change that was told.
  seen: u64,
}

impl ListWatch {
  /// Waits until something is new, and tells of each chat once, however much has changed in it. Dropping the future loses
  /// nothing. After an error it can be asked again.
  pub async fn next(&mut self) -> Result<Vec<ListNews>, ChatError> {
    let seen = self.seen;
    // It cannot fail: `list` holds the sender.
    let _ = self.newest.wait_for(|newest| *newest > seen).await;
    let (changed, newest) = {
      let marks = self.list.marks();
      let new = marks.iter().filter(|(_, mark)| mark.changed > seen);
      let mut changed: Vec<_> = new.map(|(chat, mark)| (mark.changed, *chat)).collect();
      changed.sort_unstable();
      (changed, *self.newest.borrow())
    };
    let read = self.list.store.read(move |look| {
      let find = |(_, chat)| Ok((chat, database::listed(look, chat)?));
      changed.into_iter().map(find).collect::<rusqlite::Result<Vec<_>>>()
    });
    let mut found = read.await?;
    self
      .list
      .add_now(found.iter_mut().filter_map(|(_, listed)| listed.as_mut()));
    self.seen = newest;
    let news = found.into_iter().map(|(chat, listed)| match listed {
      Some(listed) => ListNews::Chat(listed),
      None => ListNews::Gone(chat),
    });
    Ok(news.collect())
  }
}

/// Does all of it, also when nobody waits for it any more.
pub(super) async fn to_its_end<T: Send + 'static>(
  work: impl Future<Output = Result<T, ChatError>> + Send + 'static,
) -> Result<T, ChatError> {
  let done = tokio::spawn(work).await;
  done.unwrap_or(Err(ChatError::Store(StoreError::Broken)))
}
