use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use rusqlite::Transaction;
use simpleharness_link::chat::{ChatId, Entry, Listed, Now, Outcome};
use simpleharness_link::goal::Goal;
use tokio::sync::watch;

use super::between::Between;
use super::later::Timetable;
use super::{ChatError, database};
use crate::clock::Clock;
use crate::store::{Store, StoreError};
use crate::times::millis;

#[derive(Clone, Debug)]
pub enum Happened {
  Begins {
    agent: String,
    account: String,
  },
  Entry(Arc<Entry>),
  Goal(Option<Box<Goal>>),
  /// Comes after the entries that have brought it about.
  Now(Now),
  Deleted,
}

/// It runs while the chat is locked, so it can only hand on what it hears.
pub type Listener = Box<dyn Fn(ChatId, Happened) + Send + Sync>;

pub(super) struct List {
  pub store: Arc<Store>,
  pub clock: Arc<dyn Clock>,
  listener: OnceLock<Listener>,
  marks: Mutex<HashMap<ChatId, Mark>>,
  /// It only grows while `marks` is held.
  newest: watch::Sender<u64>,
  pub timetable: Timetable,
  pub between: Arc<Between>,
}

#[derive(Default)]
struct Mark {
  changed: u64,
  now: Now,
  /// The database gets this a moment later. `None` if only the database knows it.
  ended: Option<Outcome>,
}

impl List {
  pub fn new(store: Arc<Store>, clock: Arc<dyn Clock>, between: Arc<Between>) -> Self {
    Self {
      store,
      clock,
      listener: OnceLock::new(),
      marks: Mutex::default(),
      newest: watch::Sender::new(0),
      timetable: Timetable::default(),
      between,
    }
  }

  #[cfg(test)]
  pub fn of_a_test(store: Arc<Store>) -> Self {
    let between = Arc::new(Between::empty(store.clone()));
    Self::new(store, Arc::<crate::clock::SystemClock>::default(), between)
  }

  pub fn tell(&self, listener: Listener) {
    let _ = self.listener.set(listener);
  }

  pub fn tells(&self, chat: ChatId, happened: Happened) {
    if let Some(listener) = self.listener.get() {
      listener(chat, happened);
    }
  }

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

  /// What is new has to be in the database already.
  pub fn mark(&self, chat: ChatId) {
    self.change(chat, |_| ());
  }

  pub fn set_now(&self, chat: ChatId, now: Now, ended: Option<Outcome>) {
    self.change(chat, |mark| (mark.now, mark.ended) = (now, ended));
    self.tells(chat, Happened::Now(now));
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
      let upcoming = self.timetable.of(chat.id);
      chat.next_planned = upcoming.as_ref().map(|upcoming| millis(upcoming.next));
      chat.agent_has_planned = upcoming.is_some_and(|upcoming| upcoming.agent_has_planned);
    }
  }

  fn marks(&self) -> MutexGuard<'_, HashMap<ChatId, Mark>> {
    self.marks.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListNews {
  Chat(Listed),
  /// It can be one that was never told of.
  Gone(ChatId),
}

pub struct ListWatch {
  list: Arc<List>,
  newest: watch::Receiver<u64>,
  seen: u64,
}

impl ListWatch {
  /// Dropping the future loses nothing. After an error it can be asked again.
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

/// Also when nobody waits for it any more.
pub(super) async fn to_its_end<T: Send + 'static>(
  work: impl Future<Output = Result<T, ChatError>> + Send + 'static,
) -> Result<T, ChatError> {
  let done = tokio::spawn(work).await;
  done.unwrap_or(Err(ChatError::Store(StoreError::Broken)))
}
