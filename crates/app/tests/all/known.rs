mod accounts;
mod at_once;
mod chats;
mod connection;
pub mod remembered;
mod sending;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use lurq::app::Tree;
use lurq::app::window::WindowHandle;
use lurq::core::Effect;
use simpleharness::desk::Desk;
use simpleharness::known::{Connection, OpenChat, Opening};
use simpleharness::place::Place;
use simpleharness::story::Says;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, Shown};

use crate::support::stage::Stage;

struct Writes {
  count: Arc<AtomicUsize>,
  _counting: Effect,
}

impl Writes {
  fn of(read: impl Fn() + Send + Sync + 'static) -> Self {
    let count = Arc::new(AtomicUsize::new(0));
    let counted = count.clone();
    let counting = Effect::new(move || {
      read();
      counted.fetch_add(1, Ordering::Relaxed);
    });
    count.store(0, Ordering::Relaxed);
    Self {
      count,
      _counting: counting,
    }
  }

  fn take(&self) -> usize {
    self.count.swap(0, Ordering::Relaxed)
  }
}

fn hidden_window() -> WindowHandle {
  Tree::new().window().handle()
}

fn connection(desk: &Desk) -> Connection {
  desk.known.connection().get_untracked()
}

#[track_caller]
fn is_there(stage: &Stage, desk: &Desk) {
  stage.until("the runner is there", || connection(desk) == Connection::There);
}

#[track_caller]
fn comes_back(stage: &Stage, desk: &Desk, does: impl FnOnce()) {
  let follows = stage.asked(follow).len();
  does();
  stage.until("the runner is followed again", || {
    stage.asked(follow).len() > follows && connection(desk) == Connection::There
  });
}

fn closes(stage: &Stage, desk: Desk) {
  stage.block_on(desk.known.leave());
  drop(desk);
}

fn follow(ask: &Ask) -> Option<()> {
  matches!(ask, Ask::Follow).then_some(())
}

#[track_caller]
fn go(stage: &Stage, desk: &Desk, id: ChatId) -> OpenChat {
  desk.places.go(Place::Chat(id));
  let shown = || desk.known.shown().get_untracked();
  // If the page is being shown in another thread just then, that one shows this one as well.
  stage.until("the chat is shown", || shown().number.get_untracked() == Some(id));
  shown()
}

#[track_caller]
fn open(stage: &Stage, desk: &Desk, id: ChatId) -> OpenChat {
  let chat = go(stage, desk, id);
  stage.until("the chat is there", || chat.opening.get_untracked() == Opening::There);
  chat
}

fn new_chat(desk: &Desk) -> OpenChat {
  desk.places.go(Place::NewChat { project: None });
  desk.known.shown().get_untracked()
}

fn said(chat: &OpenChat) -> Vec<String> {
  let lines = chat.lines.get_untracked();
  let said = lines.iter().filter_map(|line| match &line.says {
    Says::You { text, .. } => Some(text.clone()),
    _ => None,
  });
  said.collect()
}

fn listed(desk: &Desk, id: ChatId) -> Option<Arc<Shown>> {
  let chats = desk.known.chats().get_untracked();
  chats.iter().find(|shown| shown.chat.id == id).cloned()
}

fn page(desk: &Desk) -> Place {
  desk.places.now().get_untracked()
}

fn opened(ask: &Ask) -> Option<(ChatId, u64, u64)> {
  match ask {
    Ask::Open { chat, after, look } => Some((*chat, *after, *look)),
    _ => None,
  }
}
