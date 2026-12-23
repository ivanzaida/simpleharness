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
use tokio::sync::{OnceCell, RwLock, RwLockWriteGuard, watch};
use tokio_util::sync::CancellationToken;

use super::refusal::refused;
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
  all: Mutex<HashMap<ChatId, Arc<Place>>>,
  /// The projects that are just being removed. Two can remove the same one.
  going: Mutex<Vec<String>>,
  commands: watch::Sender<Commands>,
}

/// No agent begins to work in the chats of this project for as long as this is held.
struct Going<'a> {
  all: &'a Mutex<Vec<String>>,
  project: &'a str,
}

impl<'a> Going<'a> {
  fn new(all: &'a Mutex<Vec<String>>, project: &'a str) -> Self {
    locked(all).push(project.into());
    Self { all, project }
  }
}

impl Drop for Going<'_> {
  fn drop(&mut self) {
    let mut all = locked(self.all);
    if let Some(at) = all.iter().position(|project| project == self.project) {
      all.swap_remove(at);
    }
  }
}

/// Where the room of a chat is, or will be.
#[derive(Default)]
struct Place {
  /// Of two who want it at the same time, one makes it and the other waits: only one can write its log.
  room: OnceCell<Arc<Room>>,
  /// Shared by those who begin something in the chat, until it has begun. Whoever ends everything has it alone.
  door: RwLock<()>,
  /// Cancelled for all who are at the door when everything is to end. Whoever comes after that gets another one.
  given_up: Mutex<CancellationToken>,
}

impl Place {
  /// Stops what works in the chat, and then also what somebody was just about to begin. Nothing begins for as long as what
  /// is given back is held.
  async fn stop(&self, what: What) -> RwLockWriteGuard<'_, ()> {
    std::mem::take(&mut *self.given_up()).cancel();
    let stop = async || match (self.room.get(), what) {
      (Some(room), What::Agent) => room.chat().stop().await,
      (Some(room), What::Everything) => room.stop_all().await,
      // Nothing works without a room.
      (None, _) => {}
    };
    // What works already does not go on until somebody else has begun.
    let (nobody, ()) = tokio::join!(self.door.write(), stop());
    stop().await;
    nobody
  }

  fn given_up(&self) -> MutexGuard<'_, CancellationToken> {
    locked(&self.given_up)
  }
}

#[derive(Clone, Copy)]
enum What {
  /// Its helper ends with it. Commands in the background go on.
  Agent,
  /// Until all of it is gone.
  Everything,
}

impl Rooms {
  pub fn new(parts: Arc<Parts>) -> Self {
    Self {
      parts,
      all: Mutex::default(),
      going: Mutex::default(),
      commands: watch::Sender::default(),
    }
  }

  pub fn commands(&self) -> watch::Receiver<Commands> {
    self.commands.subscribe()
  }

  /// Does something in the room of a chat, which is made if there is none. Whoever waits for something before this has no
  /// place at its door yet, and a stop that is asked after it would find nothing. What takes long can hear that it was
  /// given up, for whoever stops the chat waits for it.
  pub async fn enter(
    &self,
    chat: ChatId,
    work: impl AsyncFnOnce(&Room, &CancellationToken) -> Result<(), Refusal>,
  ) -> Result<(), Refusal> {
    self.enter_if(chat, async || Ok(()), work).await
  }

  /// The same for what lets an agent work. It is refused where nobody would see what the agent does.
  pub async fn begin(
    &self,
    chat: ChatId,
    work: impl AsyncFnOnce(&Room, &CancellationToken) -> Result<(), Refusal>,
  ) -> Result<(), Refusal> {
    self.enter_if(chat, async || self.has_project(chat).await, work).await
  }

  /// `can` is asked at the door. So whoever stops the chat after that stops what comes of it, too.
  async fn enter_if(
    &self,
    chat: ChatId,
    can: impl AsyncFnOnce() -> Result<(), Refusal>,
    work: impl AsyncFnOnce(&Room, &CancellationToken) -> Result<(), Refusal>,
  ) -> Result<(), Refusal> {
    // Before anything is waited for, so that whoever stops everything after this knows of it.
    let place = self.place(chat);
    let given_up = place.given_up().clone();
    let done = async {
      let _begins = place.door.read().await;
      can().await?;
      let room = place.room.get_or_try_init(|| self.make(chat)).await?;
      work(room, &given_up).await
    };
    let done = done.await;
    self.clear(chat, &place);
    done
  }

  /// Refuses a chat whose project the person has removed, or is just removing.
  async fn has_project(&self, chat: ChatId) -> Result<(), Refusal> {
    let project = self.parts.chats.listed(chat).await?.project;
    // In this order: it is taken from here only when it is no longer in the settings.
    let is_going = locked(&self.going).contains(&project);
    if is_going || self.parts.settings.now().project(&project).is_none() {
      return Err(refused(format!(
        "The project of this chat was removed: `{project}`. Add the folder again to go on here."
      )));
    }
    Ok(())
  }

  async fn make(&self, chat: ChatId) -> Result<Arc<Room>, Refusal> {
    let room = Room::open(self.parts.clone(), chat).await?;
    // It ends with the room.
    tokio::spawn(hand_on(chat, room.tasks().watch(), self.commands.clone()));
    Ok(room)
  }

  /// Stops everything in a chat, and does this before anything can begin there again. If it is done, the room goes.
  pub async fn close(&self, chat: ChatId, end: impl AsyncFnOnce() -> Result<(), Refusal>) -> Result<(), Refusal> {
    let place = self.place(chat);
    let nobody = place.stop(What::Everything).await;
    let done = end().await;
    if done.is_ok() {
      self.all().remove(&chat);
    }
    drop(nobody);
    self.clear(chat, &place);
    done
  }

  /// Stops everything in the chats of a project, and then does what takes the project away. No agent begins to work in them
  /// from now on, unless that fails. Their rooms stay, for somebody may add the project again.
  pub async fn close_project<T>(
    &self,
    project: &str,
    end: impl AsyncFnOnce() -> Result<T, Refusal>,
  ) -> Result<T, Refusal> {
    // Before anything is waited for, so that it counts for all that is asked after this.
    let _going = Going::new(&self.going, project);
    let chats = self.parts.chats.list(project).await?;
    // Whoever comes to a chat that has no place yet is refused.
    let there = |chat: ChatId| Some((chat, self.all().get(&chat)?.clone()));
    let places: Vec<_> = chats.iter().filter_map(|listed| there(listed.id)).collect();
    let stop = async |(chat, place): &(ChatId, Arc<Place>)| {
      drop(place.stop(What::Everything).await);
      self.clear(*chat, place);
    };
    join_all(places.iter().map(stop)).await;
    end().await
  }

  /// Stops the agent of a chat, also one that is just about to begin.
  pub async fn stop(&self, chat: ChatId) {
    // Before anything is waited for, so that it does not end what is begun after this.
    let place = self.place(chat);
    drop(place.stop(What::Agent).await);
    self.clear(chat, &place);
  }

  /// The room of a chat, if there is one.
  pub fn there(&self, chat: ChatId) -> Option<Arc<Room>> {
    self.all().get(&chat)?.room.get().cloned()
  }

  pub fn works(&self) -> bool {
    let places = self.places();
    places
      .iter()
      .filter_map(|place| place.room.get())
      .any(|room| room.works())
  }

  /// Stops everything in every chat, and waits until it is gone.
  pub async fn stop_all(&self) {
    let places = self.places();
    join_all(
      places
        .iter()
        .map(async |place| drop(place.stop(What::Everything).await)),
    )
    .await;
  }

  fn place(&self, chat: ChatId) -> Arc<Place> {
    self.all().entry(chat).or_default().clone()
  }

  /// Leaves no place behind in which no room was made: the chat may not even be there.
  fn clear(&self, chat: ChatId, place: &Arc<Place>) {
    let mut all = self.all();
    let is_it = all.get(&chat).is_some_and(|there| Arc::ptr_eq(there, place));
    // The list has it, and we do. Nobody else can get it now.
    if is_it && !place.room.initialized() && Arc::strong_count(place) == 2 {
      all.remove(&chat);
    }
  }

  fn places(&self) -> Vec<Arc<Place>> {
    self.all().values().cloned().collect()
  }

  fn all(&self) -> MutexGuard<'_, HashMap<ChatId, Arc<Place>>> {
    locked(&self.all)
  }
}

fn locked<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
  what.lock().unwrap_or_else(PoisonError::into_inner)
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
