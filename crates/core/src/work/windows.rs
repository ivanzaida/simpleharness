use std::collections::{HashMap, VecDeque};
use std::future::pending;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::FutureExt;
use simpleharness_link::agent::AccountUsage;
use simpleharness_link::chat::{ChatId, Listed, Next};
use simpleharness_link::crash::Crash;
use simpleharness_link::messages::{Messages, News, Refusal, Shown};
use simpleharness_link::serve::{Untold, Window};
use simpleharness_link::storage::Storage;
use simpleharness_link::terminal::Said;
use simpleharness_link::told;
use simpleharness_link::update::Update;
use simpleharness_link::wire::{LONGEST, WireError};
use tokio::sync::watch;
use tokio::sync::watch::error::RecvError;
use tokio::task::JoinHandle;
use tokio::time::sleep;
use tokio_util::sync::{CancellationToken, DropGuard};

use super::notices::Notices;
use super::origins::Origins;
use super::room::Parts;
use super::rooms::Commands;
use super::terminals::All;
use crate::conversation::{Chat, ChatError, ListNews, ListWatch, Watch};
use crate::mcp::servers::Hold;
use crate::terminal::is_possible;

const NEXT_TRY: Duration = Duration::from_secs(1);
const REMEMBERED: usize = 100;

pub struct Windows {
  parts: Arc<Parts>,
  commands: watch::Receiver<Commands>,
  terminals: watch::Receiver<All>,
  notices: Arc<Notices>,
  updates: watch::Receiver<Update>,
  storage: watch::Receiver<Option<Storage>>,
  crash: watch::Receiver<Option<Box<Crash>>>,
  origins: Arc<Origins>,
  all: Mutex<Vec<Arc<Seat>>>,
  last: AtomicU64,
}

struct Seat {
  number: u64,
  window: Window<Messages>,
  overview: Mutex<Option<Telling>>,
  looks: Mutex<Looks>,
  of_new_chat: Mutex<Option<Hold>>,
  wants_origins: watch::Sender<bool>,
}

/// A chat that has to be read first is opened after what was asked behind it. So the numbers say what was meant last,
/// and not the time.
#[derive(Default)]
struct Looks {
  open: HashMap<ChatId, Look>,
  /// An opening can come after its end. One that comes later still than this knows is told for nothing, for the window
  /// passes it over.
  closed: VecDeque<(ChatId, u64)>,
}

struct Look {
  number: u64,
  telling: Telling,
}

impl Looks {
  fn open(&mut self, chat: ChatId, number: u64, tell: impl Future<Output = Result<(), Untold>> + Send + 'static) {
    let newer = self.open.get(&chat).is_some_and(|look| look.number >= number);
    let closed = self.closed.iter().any(|(closed, to)| *closed == chat && *to >= number);
    if newer || closed {
      return;
    }
    self.closed.retain(|(closed, _)| *closed != chat);
    let before = self.open.remove(&chat).map(|look| look.telling);
    // Those of chats that were deleted have ended by themselves.
    self.open.retain(|_, look| !look.telling.task.is_finished());
    let telling = Telling::begin(before, tell);
    self.open.insert(chat, Look { number, telling });
  }

  fn close(&mut self, chat: ChatId, to: u64) -> Option<Telling> {
    if self.open.get(&chat).is_some_and(|look| look.number > to) {
      return None;
    }
    let before = self.closed.iter().position(|(closed, _)| *closed == chat);
    let before = before.and_then(|at| self.closed.remove(at));
    let to = before.map_or(to, |(_, before)| before.max(to));
    self.closed.push_back((chat, to));
    if self.closed.len() > REMEMBERED {
      self.closed.pop_front();
    }
    self.open.remove(&chat).map(|look| look.telling)
  }
}

struct Telling {
  stop: DropGuard,
  task: JoinHandle<()>,
}

impl Telling {
  /// A window never gets an older state after a newer one, so this waits until `before` has said its last word.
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
  pub fn new(
    parts: Arc<Parts>,
    (commands, terminals): (watch::Receiver<Commands>, watch::Receiver<All>),
    notices: Arc<Notices>,
    updates: watch::Receiver<Update>,
    storage: watch::Receiver<Option<Storage>>,
    crash: watch::Receiver<Option<Box<Crash>>>,
    origins: Arc<Origins>,
  ) -> Arc<Self> {
    Arc::new(Self {
      parts,
      commands,
      terminals,
      notices,
      updates,
      storage,
      crash,
      origins,
      all: Mutex::default(),
      last: AtomicU64::new(0),
    })
  }

  pub async fn follow(self: &Arc<Self>, window: &Window<Messages>) -> Result<(), Refusal> {
    let seat = self.seat(window);
    let overview = Overview {
      window: window.clone(),
      parts: self.parts.clone(),
      // Before the list is read, so that no change is missed.
      commands: self.commands.clone(),
      terminals: self.terminals.clone(),
      usage: self.parts.usage.follow(),
      updates: self.updates.clone(),
      storage: self.storage.clone(),
      crash: self.crash.clone(),
      origins: self.origins.clone(),
      wants_origins: seat.wants_origins.subscribe(),
      told: HashMap::new(),
    };
    self.parts.pages.comes(window);
    let (chats, list) = self.parts.chats.watch().await?;
    let mut place = locked(&seat.overview);
    *place = Some(Telling::begin(place.take(), overview.tell(chats, list)));
    Ok(())
  }

  pub async fn open(
    self: &Arc<Self>,
    window: &Window<Messages>,
    chat: ChatId,
    after: u64,
    look: u64,
  ) -> Result<u64, Refusal> {
    let opened = self.parts.chats.chat(chat).await?;
    let watch = opened.watch(after);
    let last = watch.newest_when_made();
    let tell = tell_chat(window.clone(), opened, watch, look, self.commands.clone());
    let servers = self.parts.servers.hold(chat);
    let tell = async move {
      let _connected = servers;
      tell.await
    };
    locked(&self.seat(window).looks).open(chat, look, tell);
    Ok(last)
  }

  pub async fn close(self: &Arc<Self>, window: &Window<Messages>, chat: ChatId, look: u64) {
    let telling = locked(&self.seat(window).looks).close(chat, look);
    if let Some(telling) = telling {
      telling.end().await;
    }
  }

  pub fn holds_servers(self: &Arc<Self>, window: &Window<Messages>, servers: Vec<String>) {
    let seat = self.seat(window);
    // One that is in both stays connected.
    let hold = self.parts.servers.hold_for_new_chat(servers);
    let before = locked(&seat.of_new_chat).replace(hold);
    drop(before);
  }

  pub fn number(self: &Arc<Self>, window: &Window<Messages>) -> u64 {
    self.seat(window).number
  }

  pub fn looks_at(self: &Arc<Self>, window: &Window<Messages>, chat: Option<ChatId>) {
    let number = self.seat(window).number;
    self.notices.looks_at(number, chat);
    self.parts.pages.looks_at(window, chat);
    // An ask can be heard after its window has gone, and then nobody would take this back.
    if window.gone().now_or_never().is_some() {
      self.notices.looks_at(number, None);
    }
  }

  pub fn is_used(self: &Arc<Self>, window: &Window<Messages>, is_elsewhere: bool) {
    self.notices.is_used_in(is_elsewhere.then(|| window.clone()));
  }

  pub fn follows_origins(self: &Arc<Self>, window: &Window<Messages>) {
    self.seat(window).wants_origins.send_replace(true);
  }

  pub fn is_anybody_there(&self) -> bool {
    // One that has gone a moment ago can still have its seat.
    let is_there = |seat: &Arc<Seat>| seat.window.gone().now_or_never().is_none();
    locked(&self.all).iter().any(is_there)
  }

  pub fn leave_all(&self) {
    locked(&self.all).clear();
  }

  fn seat(self: &Arc<Self>, window: &Window<Messages>) -> Arc<Seat> {
    let mut all = locked(&self.all);
    if let Some(seat) = all.iter().find(|seat| seat.window.is(window)) {
      return seat.clone();
    }
    let number = self.last.fetch_add(1, Ordering::Relaxed);
    let seat = Arc::new(Seat {
      number,
      window: window.clone(),
      overview: Mutex::default(),
      looks: Mutex::default(),
      of_new_chat: Mutex::default(),
      wants_origins: watch::Sender::default(),
    });
    all.push(seat.clone());
    let (windows, window) = (Arc::downgrade(self), window.clone());
    tokio::spawn(async move {
      window.gone().await;
      if let Some(windows) = windows.upgrade() {
        windows.parts.chats.window_is_gone(number);
        locked(&windows.all).retain(|seat| !seat.window.is(&window));
        windows.notices.looks_at(number, None);
      }
    });
    seat
  }
}

struct Overview {
  window: Window<Messages>,
  parts: Arc<Parts>,
  commands: watch::Receiver<Commands>,
  terminals: watch::Receiver<All>,
  usage: watch::Receiver<Vec<AccountUsage>>,
  updates: watch::Receiver<Update>,
  storage: watch::Receiver<Option<Storage>>,
  crash: watch::Receiver<Option<Box<Crash>>>,
  origins: Arc<Origins>,
  wants_origins: watch::Receiver<bool>,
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
    let mut limits = self.parts.limits.follow();
    let now = limits.borrow_and_update().clone();
    self.say(News::Limits(now)).await?;
    let now = self.usage.borrow_and_update().clone();
    self.say(News::Usage(now)).await?;
    let mut held = self.parts.chats.between().held();
    let now = held.borrow_and_update().clone();
    self.say(News::Held(now)).await?;
    let mut not_read = self.parts.chats.between().not_read();
    let now = not_read.borrow_and_update().clone();
    self.say(News::NotRead(now)).await?;
    let now = self.updates.borrow_and_update().clone();
    self.say(News::Update(now)).await?;
    self.tell_of_storage().await?;
    let now = self.crash.borrow_and_update().clone();
    self.say(News::Crash(now)).await?;
    let mut origins = None;
    if *self.wants_origins.borrow_and_update() {
      let followed = origins.insert(self.origins.follow());
      let now = followed.borrow_and_update().clone();
      self.say(News::Origins(now)).await?;
    }
    self.say_of_terminal(None, Said::Possible(is_possible())).await?;
    let mut terminals = All::new();
    self.tell_of_terminals(&mut terminals).await?;
    let mut worktrees = self.parts.worktrees.follow();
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
        Ok(()) = limits.changed() => {
          let now = limits.borrow_and_update().clone();
          self.say(News::Limits(now)).await?;
        }
        Ok(()) = self.usage.changed() => {
          let now = self.usage.borrow_and_update().clone();
          self.say(News::Usage(now)).await?;
        }
        Ok(()) = held.changed() => {
          let now = held.borrow_and_update().clone();
          self.say(News::Held(now)).await?;
        }
        Ok(()) = not_read.changed() => {
          let now = not_read.borrow_and_update().clone();
          self.say(News::NotRead(now)).await?;
        }
        Ok(()) = worktrees.changed() => self.say(News::WorktreesChanged).await?,
        Ok(()) = self.updates.changed() => {
          let now = self.updates.borrow_and_update().clone();
          self.say(News::Update(now)).await?;
        }
        Ok(()) = self.storage.changed() => self.tell_of_storage().await?,
        Ok(()) = self.crash.changed() => {
          let now = self.crash.borrow_and_update().clone();
          self.say(News::Crash(now)).await?;
        }
        Ok(()) = self.wants_origins.changed() => {
          let followed = origins.insert(self.origins.follow());
          let now = followed.borrow_and_update().clone();
          self.say(News::Origins(now)).await?;
        }
        Ok(()) = have_changed(&mut origins) => {
          let now = origins.as_mut().map(|origins| origins.borrow_and_update().clone());
          self.say(News::Origins(now.unwrap_or_default())).await?;
        }
        Ok(()) = self.terminals.changed() => self.tell_of_terminals(&mut terminals).await?,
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

  async fn say(&self, news: News) -> Result<(), Untold> {
    self.window.tell_at_its_pace(&news).await
  }

  async fn tell_of_storage(&mut self) -> Result<(), Untold> {
    let now = self.storage.borrow_and_update().clone();
    match now {
      Some(now) => self.say(News::Storage(now)).await,
      None => Ok(()),
    }
  }

  async fn say_of_terminal(&self, chat: Option<ChatId>, said: Said) -> Result<(), Untold> {
    self.say(News::Terminal { chat, said }).await
  }

  async fn tell_of_terminals(&mut self, told: &mut All) -> Result<(), Untold> {
    let now = self.terminals.borrow_and_update().clone();
    let before = std::mem::replace(told, now.clone());
    for (chat, terminal) in &before {
      if !now.contains_key(chat) {
        self.say_of_terminal(Some(*chat), Said::Closed(terminal.id)).await?;
      }
    }
    for (chat, terminal) in now {
      if before.get(&chat) != Some(&terminal) {
        self
          .say_of_terminal(Some(chat), Said::Terminal(Box::new(terminal)))
          .await?;
      }
    }
    Ok(())
  }

  async fn tell_of(&mut self, changed: ListNews) -> Result<(), Untold> {
    let news = match changed {
      ListNews::Chat(chat) => {
        let commands = self.commands.borrow().running();
        match commands.get(&chat.id) {
          Some(count) => self.told.insert(chat.id, *count),
          None => self.told.remove(&chat.id),
        };
        News::Chat(self.shown(*chat))
      }
      ListNews::Gone(chat) => {
        self.told.remove(&chat);
        News::Gone(chat)
      }
    };
    self.say(news).await
  }

  async fn tell_of_commands(&mut self) -> Result<(), Untold> {
    let now = self.commands.borrow_and_update().running();
    let known = self.told.keys().filter(|chat| !now.contains_key(chat));
    let mut others: Vec<_> = known.copied().collect();
    let changed = now.iter().filter(|(chat, count)| self.told.get(chat) != Some(count));
    others.extend(changed.map(|(chat, _)| *chat));
    for chat in others {
      match self.parts.chats.listed(chat).await {
        Ok(chat) => self.tell_of(ListNews::Chat(Box::new(chat))).await?,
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

async fn have_changed<T>(followed: &mut Option<watch::Receiver<T>>) -> Result<(), RecvError> {
  match followed {
    Some(followed) => followed.changed().await,
    None => pending().await,
  }
}

async fn tell_chat(
  window: Window<Messages>,
  chat: Arc<Chat>,
  mut watch: Watch,
  look: u64,
  mut commands: watch::Receiver<Commands>,
) -> Result<(), Untold> {
  chat.refresh_changes();
  let mut changed = chat.changed_files();
  let chat = chat.id();
  let (mut told, mut told_files) = (None, None);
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
    let files = changed.borrow_and_update().clone();
    if told_files.as_ref() != Some(&files) {
      let news = News::Changes {
        chat,
        look,
        files: (*files).clone(),
      };
      window.tell_at_its_pace(&news).await?;
      told_files = Some(files);
    }
    let next = tokio::select! {
      next = watch.next() => next,
      Ok(()) = commands.changed() => continue,
      Ok(()) = changed.changed() => continue,
    };
    let next = match next {
      Ok(next) => next,
      Err(error) => {
        let why = error.told().whole();
        return window.tell_at_its_pace(&News::Lost { chat, look, why }).await;
      }
    };
    match tell_next(&window, chat, look, next).await {
      Err(Untold::NotSent(error)) => {
        let why = told!("chat.next_not_sent", why = error.told());
        return window.tell_at_its_pace(&News::Lost { chat, look, why }).await;
      }
      told => told?,
    }
  }
}

async fn tell_next(window: &Window<Messages>, chat: ChatId, look: u64, next: Next) -> Result<(), Untold> {
  // Avoid packing all fifty bodies together. JSON escaping and entries can also put a smaller update over the limit.
  let large = matches!(&next, Next::Waiting { waiting, .. } if waiting.iter().map(|row| row.words.len()).sum::<usize>() >= LONGEST);
  let news = News::Next { chat, look, next };
  if !large {
    match window.tell_at_its_pace(&news).await {
      Err(Untold::NotSent(WireError::TooLong { .. })) => {}
      result => return result,
    }
  }
  let send = async |next| window.tell_at_its_pace(&News::Next { chat, look, next }).await;
  let part = |entries, waiting| Next::Waiting {
    entries,
    waiting,
    more: true,
    entered: Vec::new(),
    takes_messages: false,
    untold: Vec::new(),
    planned: Vec::new(),
    goal: None,
    suggestion: None,
  };
  let News::Next { mut next, .. } = news else {
    unreachable!()
  };
  match &mut next {
    Next::Waiting { entries, waiting, .. } => {
      for entry in entries.drain(..) {
        send(part(vec![entry], Vec::new())).await?;
      }
      for row in waiting.drain(..) {
        send(part(Vec::new(), vec![row])).await?;
      }
    }
    Next::Entries(entries) => {
      for entry in entries.drain(..) {
        send(Next::Entries(vec![entry])).await?;
      }
      return Ok(());
    }
    Next::Back(_) => {}
  }
  send(next).await
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
  mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
  use std::future::pending;

  use super::*;

  #[tokio::test]
  async fn runner_forgets_what_a_window_has_closed_long_ago() {
    let mut looks = Looks::default();
    for chat in 0..10 * REMEMBERED as u64 {
      looks.open(chat, 2 * chat + 1, pending());
      assert!(looks.close(chat, 2 * chat + 1).is_some());
      looks.open(chat, 2 * chat, pending());
      assert!(looks.close(chat, 2 * chat).is_none());
      looks.open(chat, 2 * chat + 1, pending());
      assert!(looks.open.is_empty());
    }
    assert_eq!(looks.closed.len(), REMEMBERED);
    looks.open(1, 5000, pending());
    looks.open(0, 5001, async { Ok(()) });
    while !looks.open[&0].telling.task.is_finished() {
      tokio::task::yield_now().await;
    }
    looks.open(2, 5002, pending());
    let mut open: Vec<_> = looks.open.keys().copied().collect();
    open.sort_unstable();
    assert_eq!(open, [1, 2]);
  }
}
