//! The windows that are connected, and what each of them follows.
//!
//! Each thing that a window follows has a task of its own, which looks how it is now, tells that, and only then looks
//! again. So a window never gets an older state after a newer one, and one that is slow gets fewer of them. When it follows
//! the same thing anew, the new task begins after the last word of the old one.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use simpleharness_link::chat::{ChatId, Listed};
use simpleharness_link::messages::{Messages, News, Refusal, Shown};
use simpleharness_link::serve::{Untold, Window};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::sleep;
use tokio_util::sync::{CancellationToken, DropGuard};

use super::refusal::sentence;
use super::room::Parts;
use super::rooms::Commands;
use crate::conversation::{Chat, ChatError, ListNews, ListWatch};

/// After the list of chats could not be read.
const NEXT_TRY: Duration = Duration::from_secs(1);

pub struct Windows {
  parts: Arc<Parts>,
  commands: watch::Receiver<Commands>,
  all: Mutex<Vec<Arc<Seat>>>,
}

/// One window, for as long as it is there.
struct Seat {
  window: Window<Messages>,
  overview: Mutex<Option<Telling>>,
  chats: Mutex<HashMap<ChatId, Telling>>,
}

/// Tells a window of one thing. Dropping it ends that.
struct Telling {
  stop: DropGuard,
  task: JoinHandle<()>,
}

impl Telling {
  /// Tells it after `before` has said its last word.
  fn begin(before: Option<Self>, tell: impl Future<Output = Result<(), Untold>> + Send + 'static) -> Self {
    let stop = CancellationToken::new();
    let stopped = stop.clone();
    let task = tokio::spawn(async move {
      if let Some(before) = before {
        before.end().await;
      }
      if let Some(Err(error @ Untold::NotSent(_))) = stopped.run_until_cancelled(tell).await {
        tracing::error!(%error, "a window is not told of something any more");
      }
    });
    let stop = stop.drop_guard();
    Self { stop, task }
  }

  async fn end(self) {
    drop(self.stop);
    // If it broke, that is in the log already.
    let _ = self.task.await;
  }
}

impl Windows {
  pub fn new(parts: Arc<Parts>, commands: watch::Receiver<Commands>) -> Arc<Self> {
    Arc::new(Self {
      parts,
      commands,
      all: Mutex::default(),
    })
  }

  /// Tells a window of everything but what happens in the chats: first how it is, and then each change.
  pub async fn follow(self: &Arc<Self>, window: &Window<Messages>) -> Result<(), Refusal> {
    let overview = Overview {
      window: window.clone(),
      parts: self.parts.clone(),
      // Before the list is read, so that no change is missed.
      commands: self.commands.clone(),
      told: HashMap::new(),
    };
    let (chats, list) = self.parts.chats.watch().await?;
    let seat = self.seat(window);
    let mut place = locked(&seat.overview);
    *place = Some(Telling::begin(place.take(), overview.tell(chats, list)));
    Ok(())
  }

  /// Tells a window what happens in a chat, from behind this entry on.
  pub async fn open(
    self: &Arc<Self>,
    window: &Window<Messages>,
    chat: ChatId,
    after: u64,
    look: u64,
  ) -> Result<(), Refusal> {
    let tell = tell_chat(
      window.clone(),
      self.parts.chats.chat(chat).await?,
      after,
      look,
      self.commands.clone(),
    );
    let seat = self.seat(window);
    let mut chats = locked(&seat.chats);
    let before = chats.remove(&chat);
    chats.insert(chat, Telling::begin(before, tell));
    Ok(())
  }

  pub async fn close(self: &Arc<Self>, window: &Window<Messages>, chat: ChatId) {
    let telling = locked(&self.seat(window).chats).remove(&chat);
    if let Some(telling) = telling {
      telling.end().await;
    }
  }

  /// Nobody is told anything any more.
  pub fn leave_all(&self) {
    locked(&self.all).clear();
  }

  fn seat(self: &Arc<Self>, window: &Window<Messages>) -> Arc<Seat> {
    let mut all = locked(&self.all);
    if let Some(seat) = all.iter().find(|seat| seat.window.is(window)) {
      return seat.clone();
    }
    let seat = Arc::new(Seat {
      window: window.clone(),
      overview: Mutex::default(),
      chats: Mutex::default(),
    });
    all.push(seat.clone());
    let (windows, window) = (Arc::downgrade(self), window.clone());
    // Every window goes at some time, at the latest when the runner ends. Nobody waits for this task.
    tokio::spawn(async move {
      window.gone().await;
      if let Some(windows) = windows.upgrade() {
        locked(&windows.all).retain(|seat| !seat.window.is(&window));
      }
    });
    seat
  }
}

struct Overview {
  window: Window<Messages>,
  parts: Arc<Parts>,
  commands: watch::Receiver<Commands>,
  /// Of how many commands the window knows, for each chat that has any.
  told: HashMap<ChatId, u32>,
}

impl Overview {
  async fn tell(mut self, chats: Vec<Listed>, mut list: ListWatch) -> Result<(), Untold> {
    let mut settings = self.parts.settings.follow();
    let now = settings.borrow_and_update().clone();
    self.say(News::Settings((*now).clone())).await?;
    let mut servers = self.parts.servers.states();
    let now = servers.borrow_and_update().clone();
    self.say(News::Servers(now)).await?;
    self.told = self.commands.borrow_and_update().running();
    let chats = chats.into_iter().map(|chat| self.shown(chat)).collect();
    self.say(News::Chats(chats)).await?;
    loop {
      tokio::select! {
        Ok(()) = settings.changed() => {
          let now = settings.borrow_and_update().clone();
          self.say(News::Settings((*now).clone())).await?;
        }
        Ok(()) = servers.changed() => {
          let now = servers.borrow_and_update().clone();
          self.say(News::Servers(now)).await?;
        }
        Ok(()) = self.commands.changed() => self.tell_of_commands().await?,
        changed = list.next() => match changed {
          Ok(changed) => {
            for changed in changed {
              self.tell_of(changed).await?;
            }
          }
          Err(error) => {
            tracing::warn!(%error, "the list of chats cannot be read");
            sleep(NEXT_TRY).await;
          }
        },
      }
    }
  }

  /// Not faster than the window takes it. Whatever changes meanwhile is told as it is then.
  async fn say(&self, news: News) -> Result<(), Untold> {
    self.window.tell_at_its_pace(&news).await
  }

  async fn tell_of(&mut self, changed: ListNews) -> Result<(), Untold> {
    let news = match changed {
      ListNews::Chat(chat) => {
        let commands = self.commands.borrow().running();
        match commands.get(&chat.id) {
          Some(count) => self.told.insert(chat.id, *count),
          None => self.told.remove(&chat.id),
        };
        News::Chat(self.shown(chat))
      }
      ListNews::Gone(chat) => {
        self.told.remove(&chat);
        News::Gone(chat)
      }
    };
    self.say(news).await
  }

  /// Of each chat in which another number of commands runs than the window knows.
  async fn tell_of_commands(&mut self) -> Result<(), Untold> {
    let now = self.commands.borrow_and_update().running();
    let known = self.told.keys().filter(|chat| !now.contains_key(chat));
    let mut others: Vec<_> = known.copied().collect();
    let changed = now.iter().filter(|(chat, count)| self.told.get(chat) != Some(count));
    others.extend(changed.map(|(chat, _)| *chat));
    for chat in others {
      match self.parts.chats.listed(chat).await {
        Ok(chat) => self.tell_of(ListNews::Chat(chat)).await?,
        // The list itself says so.
        Err(ChatError::Gone) => _ = self.told.remove(&chat),
        // With the next change it is looked up again.
        Err(error) => tracing::warn!(%error, chat, "a chat in the list cannot be read"),
      }
    }
    Ok(())
  }

  fn shown(&self, chat: Listed) -> Shown {
    let commands = self.told.get(&chat.id).copied().unwrap_or(0);
    Shown { chat, commands }
  }
}

/// Goes on until the chat is deleted or cannot be read.
async fn tell_chat(
  window: Window<Messages>,
  chat: Arc<Chat>,
  after: u64,
  look: u64,
  mut commands: watch::Receiver<Commands>,
) -> Result<(), Untold> {
  let mut watch = chat.watch(after);
  let chat = chat.id();
  let mut told = None;
  loop {
    let tasks = commands.borrow_and_update().of(chat);
    if told.as_ref() != Some(&tasks) {
      let news = News::Tasks {
        chat,
        look,
        tasks: (*tasks).clone(),
      };
      window.tell_at_its_pace(&news).await?;
      told = Some(tasks);
    }
    let next = tokio::select! {
      next = watch.next() => next,
      Ok(()) = commands.changed() => continue,
    };
    let news = match next {
      Ok(next) => News::Next { chat, look, next },
      Err(error) => {
        let why = sentence(&error);
        return window.tell_at_its_pace(&News::Lost { chat, look, why }).await;
      }
    };
    match window.tell_at_its_pace(&news).await {
      Err(Untold::NotSent(error)) => {
        let why = format!("What comes next in this chat cannot be sent: {error}.");
        return window.tell_at_its_pace(&News::Lost { chat, look, why }).await;
      }
      told => told?,
    }
  }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
  mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
