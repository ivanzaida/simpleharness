//! The list of chats, and the chats that are open here.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use simpleharness_link::changes::Edited;
use simpleharness_link::chat::{ChatId, Message, Next};
use simpleharness_link::messages::{Ask, Refusal, Reply, Shown};
use simpleharness_link::task::Task;

use crate::known::{Known, OpenChat, Opening, lock};
use crate::place::Place;
use crate::signals::set;
use crate::story::Story;

/// The chats that this window has.
pub struct Open {
  /// The one that has not begun.
  new: Mutex<OpenChat>,
  begun: Mutex<HashMap<ChatId, OpenChat>>,
  look: AtomicU64,
}

impl Open {
  pub fn new(new: OpenChat) -> Self {
    Self {
      new: Mutex::new(new),
      begun: Mutex::default(),
      look: AtomicU64::new(0),
    }
  }
}

/// What a chat has besides what is shown.
#[derive(Default)]
pub struct Keeping {
  story: Story,
  /// The number of its last opening. What comes with another one is of an earlier time.
  look: u64,
  /// The entry that it has to have before it is shown.
  until: Option<u64>,
}

pub fn next_identity() -> u64 {
  static NEXT: AtomicU64 = AtomicU64::new(1);
  NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Opens the chat that belongs to a place and leaves the one before. An effect calls this, so it reads no signal in the way
/// that would call it again.
pub fn show(known: &Known, place: Place, first_project: Option<String>) {
  let open = &known.0.open;
  let chat = match place {
    Place::Settings(_) => return,
    Place::NewChat { project } => {
      let chat = lock(&open.new).clone();
      if let Some(project) = project.or(first_project) {
        set(&chat.project, Some(project));
      }
      chat
    }
    Place::Chat(id) => find_or_make(known, id),
  };
  let before = known.0.shown.get_untracked();
  if chat == before {
    return;
  }
  known.0.side.turn(before.identity, chat.identity);
  known.0.shown.set(chat.clone());
  if let Some(id) = chat.number.get_untracked() {
    look(known, chat, id);
  }
  if let Some(id) = before.number.get_untracked() {
    let look = lock(&before.keeping).look;
    let known = known.clone();
    let runtime = known.0.runtime.clone();
    runtime.spawn(async move {
      let _ = known.ask(Ask::Close { chat: id, look }).await;
    });
  }
}

fn find_or_make(known: &Known, id: ChatId) -> OpenChat {
  let mut begun = lock(&known.0.open.begun);
  let chat = begun
    .entry(id)
    .or_insert_with(|| OpenChat::new(Arc::downgrade(&known.0), Some(id)))
    .clone();
  drop(begun);
  let listed = known
    .0
    .chats
    .with_untracked(|chats| chats.iter().find(|shown| shown.chat.id == id).cloned());
  put(&chat, listed);
  chat
}

fn put(chat: &OpenChat, listed: Option<Arc<Shown>>) {
  if let Some(listed) = listed {
    set(&chat.project, Some(listed.chat.project.clone()));
    set(&chat.listed, Some(listed));
  }
}

/// Asks the runner for what the chat does not have yet, and for what comes from now on.
fn look(known: &Known, chat: OpenChat, id: ChatId) {
  let look = known.0.open.look.fetch_add(1, Ordering::Relaxed) + 1;
  let after = {
    let mut keeping = lock(&chat.keeping);
    keeping.look = look;
    keeping.until = None;
    keeping.story.last()
  };
  let known = known.clone();
  let runtime = known.0.runtime.clone();
  runtime.spawn(async move {
    let opened = known.ask(Ask::Open { chat: id, after, look }).await;
    let is_left = lock(&chat.keeping).look != look;
    if is_left {
      return;
    }
    match opened {
      Ok(Reply::Opened(until)) => {
        lock(&chat.keeping).until = Some(until);
        come(&chat);
      }
      Ok(_) => {}
      Err(Refusal { sentence, .. }) => set(&chat.opening, Opening::Lost { why: sentence }),
    }
    let Some(project) = chat.project.get_untracked() else {
      return;
    };
    if let Ok(Reply::Surroundings(surroundings)) = known.ask(Ask::Surroundings(project)).await {
      set(&chat.surroundings, Some(Arc::new(surroundings)));
    }
  });
}

/// Shows what a chat has by now.
fn come(chat: &OpenChat) {
  let keeping = lock(&chat.keeping);
  let told = keeping.story.told();
  let is_there = keeping.until.is_some_and(|until| keeping.story.last() >= until);
  drop(keeping);
  set(&chat.lines, told.lines);
  set(&chat.asked, told.asked);
  set(&chat.helpers, told.helpers);
  set(&chat.context, told.context);
  set(&chat.answers, told.answers);
  if is_there {
    set(&chat.opening, Opening::There);
  }
}

fn looked_at(known: &Known, id: ChatId, look: u64) -> Option<OpenChat> {
  let chat = lock(&known.0.open.begun).get(&id).cloned()?;
  let is_this_look = lock(&chat.keeping).look == look;
  is_this_look.then_some(chat)
}

pub fn told_all(known: &Known, all: Vec<Shown>) {
  let mut all: Vec<Arc<Shown>> = all.into_iter().map(Arc::new).collect();
  sort(&mut all);
  // No signal is written while the lock is held: whoever reads it may come here again.
  let open: Vec<OpenChat> = lock(&known.0.open.begun).values().cloned().collect();
  for chat in open {
    let id = chat.number.get_untracked();
    put(&chat, all.iter().find(|shown| Some(shown.chat.id) == id).cloned());
  }
  set(&known.0.chats, all.into());
}

pub fn told(known: &Known, shown: Shown) {
  let shown = Arc::new(shown);
  let id = shown.chat.id;
  let mut all = known.0.chats.get_untracked().to_vec();
  all.retain(|other| other.chat.id != id);
  all.push(shown.clone());
  sort(&mut all);
  let open = lock(&known.0.open.begun).get(&id).cloned();
  if let Some(chat) = open {
    put(&chat, Some(shown));
  }
  set(&known.0.chats, all.into());
}

fn sort(chats: &mut [Arc<Shown>]) {
  chats.sort_by_key(|shown| std::cmp::Reverse((shown.chat.changed, shown.chat.id)));
}

pub fn gone(known: &Known, id: ChatId) {
  let left = known.0.chats.with_untracked(|chats| {
    let left = chats.iter().filter(|shown| shown.chat.id != id);
    left.cloned().collect::<Vec<_>>()
  });
  set(&known.0.chats, left.into());
  lock(&known.0.open.begun).remove(&id);
  known.0.places.forget(|place| *place == Place::Chat(id));
}

pub fn next(known: &Known, id: ChatId, look: u64, next: Next) {
  if let Some(chat) = looked_at(known, id, look) {
    lock(&chat.keeping).story.take(next);
    come(&chat);
  }
}

pub fn tasks(known: &Known, id: ChatId, look: u64, tasks: Vec<Task>) {
  if let Some(chat) = looked_at(known, id, look) {
    lock(&chat.keeping).story.tasks(&tasks);
    set(&chat.tasks, tasks.into_iter().map(Arc::new).collect());
    come(&chat);
  }
}

pub fn changes(known: &Known, id: ChatId, look: u64, files: Vec<Edited>) {
  if let Some(chat) = looked_at(known, id, look) {
    set(&chat.files, files.into_iter().map(Arc::new).collect());
  }
}

pub fn lost(known: &Known, id: ChatId, look: u64, why: String) {
  if let Some(chat) = looked_at(known, id, look) {
    set(&chat.opening, Opening::Lost { why });
  }
}

pub fn send(chat: &OpenChat) {
  let (Some(known), Some(with)) = (chat.known.upgrade().map(Known), chat.goes_with()) else {
    return;
  };
  let message = Message {
    text: chat.draft.text.get_untracked(),
    images: chat.draft.pictures.get_untracked().to_vec(),
  };
  if chat.sending.get_untracked() || message.text.trim().is_empty() && message.images.is_empty() {
    return;
  }
  chat.sending.set(true);
  set(&chat.refused, None);
  let chat = chat.clone();
  let runtime = known.0.runtime.clone();
  runtime.spawn(async move {
    let said = async {
      let id = match chat.number.get_untracked() {
        Some(id) => id,
        None => begin(&known, &chat).await?,
      };
      let say = Ask::Say {
        chat: id,
        message,
        with,
      };
      known.ask(say).await
    };
    match said.await {
      Ok(_) => {
        chat.draft.text.set(String::new());
        set(&chat.draft.pictures, Arc::default());
      }
      Err(refusal) => chat.refused.set(Some(refusal)),
    }
    chat.sending.set(false);
  });
}

/// Makes a new chat one that the runner has, and a fresh one that is new.
async fn begin(known: &Known, chat: &OpenChat) -> Result<ChatId, Refusal> {
  let project = chat.project.get_untracked().unwrap_or_default();
  let begin = Ask::Begin {
    project: project.clone(),
    mode: chat.chosen_mode.get_untracked(),
  };
  let Reply::Begun(id) = known.ask(begin).await? else {
    unreachable!("the runner answers what it is asked")
  };
  chat.number.set(Some(id));
  lock(&known.0.open.begun).insert(id, chat.clone());
  *lock(&known.0.open.new) = OpenChat::new(Arc::downgrade(&known.0), None);
  look(known, chat.clone(), id);
  let from = known.0.places.now().get_untracked();
  if matches!(from, Place::NewChat { .. }) {
    known.0.places.becomes(&from, &Place::Chat(id));
  }
  Ok(id)
}

pub fn stop(chat: &OpenChat) {
  if let Some(id) = chat.number.get_untracked() {
    ask(chat, Ask::Stop(id));
  }
}

pub fn try_again(chat: &OpenChat) {
  if let (Some(id), Some(with)) = (chat.number.get_untracked(), chat.goes_with()) {
    ask(chat, Ask::TryAgain { chat: id, with });
  }
}

/// Asks for something in a chat. A refusal stands above its message box.
fn ask(chat: &OpenChat, ask: Ask) {
  let Some(known) = chat.known.upgrade().map(Known) else {
    return;
  };
  let chat = chat.clone();
  let runtime = known.0.runtime.clone();
  runtime.spawn(async move {
    if let Err(refusal) = known.ask(ask).await {
      chat.refused.set(Some(refusal));
    }
  });
}
