//! The rooms of the chats in which something was done since the runner began.
//!
//! A room is made with the first thing to do in its chat, and stays until the chat is deleted or the runner ends. What runs
//! in the background needs it, and what the person has allowed "in this chat" is known nowhere else, nor what a command
//! has printed.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures_util::future::join_all;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::Refusal;
use simpleharness_link::task::Task;
use tokio::sync::{OnceCell, watch};

use super::room::{Parts, Room};

/// The commands of every chat that has a room.
#[derive(Default)]
pub struct Commands(HashMap<ChatId, Arc<Vec<Task>>>);

impl Commands {
  pub fn of(&self, chat: ChatId) -> Arc<Vec<Task>> {
    self.0.get(&chat).cloned().unwrap_or_default()
  }

  /// How many run in the background of each chat, without those where none does.
  pub fn running(&self) -> HashMap<ChatId, u32> {
    let running = self.0.iter().map(|(chat, tasks)| (*chat, running(tasks)));
    running.filter(|(_, count)| *count > 0).collect()
  }
}

fn running(tasks: &[Task]) -> u32 {
  let running = tasks.iter().filter(|task| task.background && !task.state.is_over());
  running.count() as u32
}

pub struct Rooms {
  parts: Arc<Parts>,
  /// Of two who want the same room at the same time, one makes it and the other waits: only one can write its log.
  all: Mutex<HashMap<ChatId, Arc<OnceCell<Arc<Room>>>>>,
  commands: watch::Sender<Commands>,
}

impl Rooms {
  pub fn new(parts: Arc<Parts>) -> Self {
    Self {
      parts,
      all: Mutex::default(),
      commands: watch::Sender::default(),
    }
  }

  pub fn commands(&self) -> watch::Receiver<Commands> {
    self.commands.subscribe()
  }

  /// The room of a chat, which is made if there is none.
  pub async fn get(&self, chat: ChatId) -> Result<Arc<Room>, Refusal> {
    // Here already, so that no place is kept for a chat that is not there.
    self.parts.chats.chat(chat).await?;
    let place = self.all().entry(chat).or_default().clone();
    let make = async || {
      let room = Room::open(self.parts.clone(), chat).await?;
      // It ends with the room.
      tokio::spawn(hand_on(chat, room.tasks().watch(), self.commands.clone()));
      Ok::<_, Refusal>(room)
    };
    place.get_or_try_init(make).await.cloned()
  }

  /// The room of a chat, if there is one.
  pub fn there(&self, chat: ChatId) -> Option<Arc<Room>> {
    self.all().get(&chat)?.get().cloned()
  }

  /// Takes it out of the list. It is gone once nobody works with it any more.
  pub fn remove(&self, chat: ChatId) {
    self.all().remove(&chat);
  }

  pub fn works(&self) -> bool {
    self.every().iter().any(|room| room.works())
  }

  /// Stops everything in every chat, and waits until it is gone.
  pub async fn stop_all(&self) {
    let rooms = self.every();
    join_all(rooms.iter().map(|room| room.stop_all())).await;
  }

  fn every(&self) -> Vec<Arc<Room>> {
    self.all().values().filter_map(|room| room.get().cloned()).collect()
  }

  fn all(&self) -> MutexGuard<'_, HashMap<ChatId, Arc<OnceCell<Arc<Room>>>>> {
    self.all.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

/// Puts the commands of a room with those of all others, for as long as there is the room.
async fn hand_on(chat: ChatId, mut tasks: watch::Receiver<Vec<Task>>, to: watch::Sender<Commands>) {
  loop {
    let now = Arc::new(tasks.borrow_and_update().clone());
    to.send_modify(|all| _ = all.0.insert(chat, now));
    if tasks.changed().await.is_err() {
      break;
    }
  }
  to.send_modify(|all| _ = all.0.remove(&chat));
}
