//! A room stays until its chat is deleted or the runner ends: what runs in the background needs it, and what the person
//! has allowed "in this chat" is known nowhere else, nor what a command has printed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

use futures_util::future::{BoxFuture, join_all};
use simpleharness_link::chat::{Begun, ChatId, Message};
use simpleharness_link::mail::{FileNow, HeldFile, Mail, OfFile, Party};
use simpleharness_link::messages::Refusal;
use simpleharness_link::task::Task;
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::woken::Became;
use simpleharness_link::worktree::{Stage, Worktree};
use tokio::sync::{OnceCell, OwnedRwLockReadGuard, RwLock, RwLockWriteGuard, watch};
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

use super::gate::{Gate, Pass, Shut};
use super::refusal::refused;
use super::room::{Parts, Room};
use super::standstill::Standstill;
use super::terminals::Terminals;
use super::worktrees::will_have;
use crate::conversation::{Chat, Cover, since_1970, stopped, title};
use crate::hidden::Hidden;
use crate::mcp::Servers;
use crate::mcp::servers::Hold;
use crate::secrets::{Covers, Secrets};
use crate::tasks::NotEnded;
use crate::worktrees::WorktreeError;
use crate::worktrees::git::GitError;

#[derive(Default)]
pub struct Commands(HashMap<ChatId, Arc<Vec<Task>>>);

impl Commands {
  pub fn of(&self, chat: ChatId) -> Arc<Vec<Task>> {
    self.0.get(&chat).cloned().unwrap_or_default()
  }

  /// Without the chats where none does.
  pub fn running(&self) -> HashMap<ChatId, u32> {
    let running = self.0.iter().map(|(chat, tasks)| (*chat, running(tasks)));
    running.filter(|(_, count)| *count > 0).collect()
  }
}

fn count_below(tasks: &[Task], folder: &Path) -> u32 {
  let small = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
  let folder = small(folder);
  let is_there = |task: &&Task| !task.state.is_over() && small(task.folder.as_ref()).starts_with(&folder);
  tasks.iter().filter(is_there).count() as u32
}

fn running(tasks: &[Task]) -> u32 {
  let running = tasks.iter().filter(|task| task.background && !task.state.is_over());
  running.count() as u32
}

pub struct Rooms {
  parts: Arc<Parts>,
  still: Arc<Standstill>,
  terminals: Arc<Terminals>,
  gate: Gate,
  all: Mutex<HashMap<ChatId, Arc<Place>>>,
  commands: watch::Sender<Commands>,
  /// By the project, so that each secret is read only once before there is a room.
  covers: Mutex<HashMap<String, Arc<Covers>>>,
}

#[derive(Default)]
struct Place {
  inside: Mutex<Arc<Inside>>,
  /// Shared by those who begin something in the chat, until it has begun. Whoever ends everything has it alone.
  door: Arc<RwLock<()>>,
  /// Cancelled for all who are at the door when everything is to end. Whoever comes after that gets another one.
  given_up: Mutex<CancellationToken>,
  /// Known before anything can work here, so that it can be stopped without the database.
  project: OnceLock<String>,
}

#[derive(Default)]
struct Inside {
  /// Of two who want it at the same time, one makes it and the other waits: only one can write its log.
  room: OnceCell<Arc<Room>>,
  going_on: OnceLock<AbortOnDropHandle<()>>,
}

impl Place {
  /// Also what somebody was just about to begin. Nothing begins for as long as what is given back is held.
  async fn stop(&self, what: What) -> RwLockWriteGuard<'_, ()> {
    std::mem::take(&mut *self.given_up()).cancel();
    let stop = async || match (self.room(), what) {
      (Some(room), What::Agent) => room.stop().await,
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

  fn inside(&self) -> Arc<Inside> {
    locked(&self.inside).clone()
  }

  fn room(&self) -> Option<Arc<Room>> {
    self.inside().room.get().cloned()
  }
}

/// Of somebody who is about to begin something in a chat. Whoever stops the chat from now on waits for that, and stops it too.
pub struct AtDoor {
  rooms: Arc<Rooms>,
  chat: ChatId,
  place: Arc<Place>,
  pub given_up: CancellationToken,
  /// For the worktree, if neither the chat nor what waits in it has a name for that.
  pub called: Option<Message>,
  _servers: Hold,
  _begins: OwnedRwLockReadGuard<()>,
  _pass: Option<Pass>,
}

impl Drop for AtDoor {
  fn drop(&mut self) {
    self.rooms.clear(self.chat, &self.place);
  }
}

#[derive(Clone, Copy)]
enum What {
  /// Its helpers end with it, those in the background too, and so does a command in JavaScript. What it has in the background itself goes
  /// on.
  Agent,
  Everything,
}

impl Rooms {
  pub fn new(parts: Arc<Parts>, still: Arc<Standstill>, terminals: Arc<Terminals>) -> Self {
    Self {
      parts,
      still,
      terminals,
      gate: Gate::default(),
      all: Mutex::default(),
      commands: watch::Sender::default(),
      covers: Mutex::default(),
    }
  }

  pub fn covers(&self, project: &str) -> Arc<Covers> {
    let make = || Covers::of(Secrets::new(self.parts.settings.clone(), project, Hidden::default()));
    locked(&self.covers).entry(project.into()).or_insert_with(make).clone()
  }

  pub fn commands(&self) -> watch::Receiver<Commands> {
    self.commands.subscribe()
  }

  /// Whoever waits for something before this has no place at its door yet, and a stop that is asked after it would find
  /// nothing. What takes long can hear that it was given up, for whoever stops the chat waits for it.
  /// It makes no worktree: that is only for something that is said.
  pub async fn enter(
    self: &Arc<Self>,
    chat: ChatId,
    work: impl AsyncFnOnce(&Room, &CancellationToken) -> Result<(), Refusal>,
  ) -> Result<(), Refusal> {
    let can = async |_: &Place| Ok(());
    self.enter_at(&self.at_door(chat, None).await, false, can, work).await
  }

  /// An update waits until the agent has answered, for its program must not start while the runner ends. While one is about to be
  /// installed nothing is asked.
  pub async fn suggests(self: &Arc<Self>, chat: ChatId, reply: u64) -> Result<(), Refusal> {
    let Some(_pass) = self.gate.enters() else {
      return Ok(());
    };
    let asked = {
      let can = async |_: &Place| Ok(());
      let suggests = async |room: &Room, given_up: &CancellationToken| room.suggests(reply, given_up).await;
      let door = self.at_door(chat, None).await;
      self.enter_at(&door, false, can, suggests).await?
    };
    if let Some(asked) = asked {
      let _ = asked.await;
    }
    Ok(())
  }

  /// For what lets an agent work. It is refused where nobody would see what the agent does.
  pub async fn begin(
    self: &Arc<Self>,
    chat: ChatId,
    work: impl AsyncFnOnce(&Room, &CancellationToken) -> Result<(), Refusal>,
  ) -> Result<(), Refusal> {
    self.begin_at(self.door_to_begin(chat).await?, work).await
  }

  /// For what goes on by itself: while an update is about to be installed it waits, for that may still fail.
  pub async fn begin_once_open(
    self: &Arc<Self>,
    chat: ChatId,
    work: impl AsyncFnOnce(&Room, &CancellationToken) -> Result<(), Refusal>,
  ) -> Result<(), Refusal> {
    let pass = self.gate.enters_once_open().await;
    self.begin_at(self.door_with(chat, pass).await?, work).await
  }

  /// Before anything else is waited for: whoever stops everything after this knows of it, and stops what comes of it.
  pub async fn door_to_begin(self: &Arc<Self>, chat: ChatId) -> Result<AtDoor, Refusal> {
    let pass = self.gate.enters().ok_or_else(|| refused(told!("update.installs")))?;
    self.door_with(chat, pass).await
  }

  async fn door_with(self: &Arc<Self>, chat: ChatId, pass: Pass) -> Result<AtDoor, Refusal> {
    let door = self.at_door(chat, Some(pass)).await;
    match self.still.lasts() {
      true => Err(stopped()),
      false => Ok(door),
    }
  }

  /// Also while nothing of the agents may go on, for the person types there.
  pub async fn door_of_terminal(self: &Arc<Self>, chat: ChatId) -> Result<AtDoor, Refusal> {
    let pass = self.gate.enters().ok_or_else(|| refused(told!("update.installs")))?;
    let door = self.at_door(chat, Some(pass)).await;
    self.has_project(chat, &door.place).await?;
    Ok(door)
  }

  /// For what makes a task of a terminal: it works there as what an agent has begun does, so it has to be found when the project goes.
  pub async fn enter_from_terminal(
    self: &Arc<Self>,
    chat: ChatId,
    work: impl AsyncFnOnce(&Room, &CancellationToken) -> Result<(), Refusal>,
  ) -> Result<(), Refusal> {
    let can = async |_: &Place| Ok(());
    self
      .enter_at(&self.door_of_terminal(chat).await?, false, can, work)
      .await
  }

  pub fn terminals(&self) -> &Arc<Terminals> {
    &self.terminals
  }

  pub fn gate(&self) -> &Gate {
    &self.gate
  }

  pub fn shuts_if_idle(&self) -> Option<Shut> {
    let is_idle = || self.parts.chats.working().is_empty() && !self.works();
    self.gate.shuts_if(is_idle)
  }

  async fn at_door(self: &Arc<Self>, chat: ChatId, pass: Option<Pass>) -> AtDoor {
    let place = self.place(chat);
    let given_up = place.given_up().clone();
    AtDoor {
      given_up,
      called: None,
      _servers: self.parts.servers.hold(chat),
      _begins: place.door.clone().read_owned().await,
      rooms: self.clone(),
      chat,
      place,
      _pass: pass,
    }
  }

  pub async fn begin_at<T>(
    &self,
    door: AtDoor,
    work: impl AsyncFnOnce(&Room, &CancellationToken) -> Result<T, Refusal>,
  ) -> Result<T, Refusal> {
    let can = async |place: &Place| self.has_project(door.chat, place).await;
    self.enter_at(&door, true, can, work).await
  }

  /// `can` is asked at the door. So whoever stops the chat after that stops what comes of it, too.
  async fn enter_at<T>(
    &self,
    door: &AtDoor,
    makes_worktree: bool,
    can: impl AsyncFnOnce(&Place) -> Result<(), Refusal>,
    work: impl AsyncFnOnce(&Room, &CancellationToken) -> Result<T, Refusal>,
  ) -> Result<T, Refusal> {
    let AtDoor {
      chat,
      place,
      given_up,
      called,
      ..
    } = door;
    can(place).await?;
    let make = async || {
      if makes_worktree {
        self.make_worktree(*chat, called.as_ref(), given_up).await?;
      }
      self.make(*chat, given_up).await
    };
    let inside = place.inside();
    let room = inside.room.get_or_try_init(make).await?;
    let going_on = || {
      let (chat, place) = (room.chat().clone(), Arc::downgrade(place));
      go_on(chat, place, self.still.clone(), self.gate.clone())
    };
    let going_on = || AbortOnDropHandle::new(tokio::spawn(going_on()));
    inside.going_on.get_or_init(going_on);
    work(room, given_up).await
  }

  /// Without a room nothing works in the chat, and none is made: that takes long in a long chat, and fails once the
  /// project's folder is gone.
  pub async fn alone<T>(
    &self,
    chat: ChatId,
    work: impl AsyncFnOnce(Option<&Room>) -> Result<T, Refusal>,
  ) -> Result<T, Refusal> {
    let place = self.place(chat);
    let nobody = place.door.write().await;
    let done = work(place.room().as_deref()).await;
    drop(nobody);
    self.clear(chat, &place);
    done
  }

  async fn has_project(&self, chat: ChatId, place: &Place) -> Result<(), Refusal> {
    let project = self.parts.chats.listed(chat).await?.project;
    // Before the settings are asked: if the project leaves them after that, `stop_project` finds this place.
    let project = place.project.get_or_init(|| project);
    if self.parts.settings.now().project(project).is_none() {
      return Err(refused(told!("project.removed", folder = project)));
    }
    Ok(())
  }

  /// The message waits in the chat meanwhile, for a worktree can take minutes.
  pub fn begin_beside(door: AtDoor, chat: Arc<Chat>) {
    tokio::spawn(async move {
      let go_on = async |room: &Room, given_up: &CancellationToken| {
        // Why it cannot go stands there already.
        let _ = room.go_on(given_up).await;
        Ok(())
      };
      let rooms = door.rooms.clone();
      if let Err(why) = rooms.begin_at(door, go_on).await {
        chat.cannot_begin(why);
      }
    });
  }

  async fn make(&self, chat: ChatId, given_up: &CancellationToken) -> Result<Arc<Room>, Refusal> {
    let room = Room::open(self.parts.clone(), chat, given_up).await?;
    // It ends with the room.
    let servers = self.parts.servers.clone();
    tokio::spawn(hand_on(chat, room.tasks().watch(), self.commands.clone(), servers));
    Ok(room)
  }

  async fn make_worktree(
    &self,
    id: ChatId,
    called: Option<&Message>,
    given_up: &CancellationToken,
  ) -> Result<(), Refusal> {
    let Parts { chats, worktrees, .. } = &*self.parts;
    let listed = chats.listed(id).await?;
    let wanted = |worktree: &&Worktree| matches!(worktree.stage, Stage::Wanted | Stage::Making);
    let Some(worktree) = listed.worktree.as_deref().filter(wanted) else {
      return Ok(());
    };
    let chat = chats.chat(id).await?;
    let next = chat.next_to_send();
    // With `called` it is made for something else, and this may wait.
    if let Some((_, by, Message { command, .. })) = next.as_ref().filter(|_| called.is_none()) {
      if self.parts.settings.now().account(&by.account).is_none() {
        return Err(refused(told!("account.gone_take_another")));
      }
      if let Some(command) = command {
        will_have(&self.parts, &listed, command, given_up).await?;
      }
    }
    let name = match self.covers(&listed.project).cover().await {
      Ok(cover) => name_of_worktree(listed.title, next.map(|(_, _, message)| message), called, &cover),
      Err(why) => {
        tracing::warn!(%why, "a worktree is not named after its chat");
        String::new()
      }
    };
    let made = worktrees.make(worktree.id, &name, id, given_up).await;
    match made {
      Ok(_) => Ok(()),
      Err(WorktreeError::Git(GitError::Stopped)) => {
        chat.hold_back();
        Err(refused(told!("chat.message_stopped")))
      }
      Err(error) => Err(error.into()),
    }
  }

  /// Refused if something goes on in one of them. Each gets a new room after it, for its folder can be another one then.
  pub async fn without<T>(
    &self,
    chats: &[ChatId],
    work: impl AsyncFnOnce(&CancellationToken) -> Result<T, Refusal>,
  ) -> Result<T, Refusal> {
    let places: Vec<_> = chats.iter().map(|chat| (*chat, self.place(*chat))).collect();
    let given_up = CancellationToken::new();
    let done = async {
      let mut nobody = Vec::new();
      for (_, place) in &places {
        let door = place.door.try_write().map_err(|_| busy())?;
        if place.room().is_some_and(|room| room.works()) {
          return Err(busy());
        }
        *place.given_up() = given_up.clone();
        nobody.push(door);
      }
      let done = work(&given_up).await?;
      // The place itself stays: somebody may wait at its door already.
      for (_, place) in &places {
        let emptied = std::mem::take(&mut *locked(&place.inside));
        drop(emptied);
      }
      Ok(done)
    };
    let done = done.await;
    places.iter().for_each(|(chat, place)| self.clear(*chat, place));
    done
  }

  /// What works in them goes on. Refused if somebody is just about to begin there.
  pub async fn while_nobody_begins<T>(
    &self,
    chats: &[ChatId],
    work: impl AsyncFnOnce(&CancellationToken) -> Result<T, Refusal>,
  ) -> Result<T, Refusal> {
    let places: Vec<_> = chats.iter().map(|chat| (*chat, self.place(*chat))).collect();
    let given_up = CancellationToken::new();
    let done = async {
      let mut nobody = Vec::new();
      for (_, place) in &places {
        nobody.push(place.door.try_write().map_err(|_| busy())?);
        *place.given_up() = given_up.clone();
      }
      work(&given_up).await
    };
    let done = done.await;
    places.iter().for_each(|(chat, place)| self.clear(*chat, place));
    done
  }

  /// `end` is done before anything can begin there again.
  pub async fn close(&self, chat: ChatId, end: impl AsyncFnOnce() -> Result<(), Refusal>) -> Result<(), Refusal> {
    let place = self.place(chat);
    let nobody = place.stop(What::Everything).await;
    let done = async {
      if let Some(left) = place.room().and_then(|room| room.tasks().terminals_not_ended()) {
        return Err(refused(left.told()));
      }
      self.terminals.ends_of(chat).await?;
      end().await
    };
    let done = done.await;
    if done.is_ok() {
      self.all().remove(&chat);
    }
    drop(nobody);
    self.clear(chat, &place);
    done
  }

  /// Only once the project has left the settings: later comers are refused at the door, all others have a place by then.
  /// If the database were asked and failed, they would go on. The rooms stay, for the project can be added again.
  pub async fn stop_project(&self, project: &str) {
    let is_of_it = |place: &Place| place.project.get().is_some_and(|its| its == project);
    let places: Vec<_> = {
      let all = self.all();
      let own = all.iter().filter(|(_, place)| is_of_it(place));
      own.map(|(chat, place)| (*chat, place.clone())).collect()
    };
    let stop = async |(chat, place): &(ChatId, Arc<Place>)| {
      drop(place.stop(What::Everything).await);
      self.clear(*chat, place);
    };
    join_all(places.iter().map(stop)).await;
    self.terminals.ends_all_in(project).await;
  }

  /// Also one that is just about to begin.
  pub async fn stop(&self, chat: ChatId) {
    // Before anything is waited for, so that it does not end what is begun after this.
    let place = self.place(chat);
    drop(place.stop(What::Agent).await);
    self.clear(chat, &place);
  }

  /// Kept with the chat before this comes back.
  pub async fn tells(self: &Arc<Self>, chat: ChatId, of: Became) -> Result<(), Refusal> {
    self.tells_by(chat, None, of).await
  }

  /// `by` is for a chat in which nobody has worked yet.
  pub fn tells_by(
    self: &Arc<Self>,
    chat: ChatId,
    by: Option<Begun>,
    of: Became,
  ) -> BoxFuture<'static, Result<(), Refusal>> {
    // Boxed, for a room that begins to work can tell another one.
    Box::pin(self.clone().tells_there(chat, by, of))
  }

  async fn tells_there(self: Arc<Self>, chat: ChatId, by: Option<Begun>, of: Became) -> Result<(), Refusal> {
    let there = self.parts.chats.chat(chat).await?;
    let Some(by) = there.last_agent().await?.or(by) else {
      return Ok(());
    };
    there.hears_of(by.clone(), of).await;
    if self.there(chat).is_none() && there.next_to_wake().is_some() {
      let rooms = self.clone();
      tokio::spawn(async move {
        // Its room has it go on.
        if let Err(why) = rooms.begin_once_open(chat, async |_, _| Ok(())).await {
          there.cannot_wake(&by, &why);
        }
      });
    }
    Ok(())
  }

  pub async fn gives_mail_back(self: &Arc<Self>, chat: ChatId, why: &Told) -> Result<(), Refusal> {
    self.gives_one_back(chat, None, why).await
  }

  /// First with the chats that have written it, and only then gone here.
  pub async fn gives_one_back(self: &Arc<Self>, chat: ChatId, untold: Option<u64>, why: &Told) -> Result<(), Refusal> {
    let there = self.parts.chats.chat(chat).await?;
    for mail in there.unread_from_others(untold) {
      let Some(from) = mail.from.chat() else { continue };
      let title = self.parts.chats.listed(chat).await?.title;
      let of = Mail {
        from: mail.to.clone(),
        to: Party::Chat {
          chat,
          title,
          agent: String::new(),
        },
        entry: None,
        unread: Some(why.clone().whole()),
        ..mail.clone()
      };
      match self.tells(from, of.into()).await {
        Ok(()) => {}
        Err(_) if self.parts.chats.chat(from).await.is_err() => {}
        Err(why) => return Err(why),
      }
      there.is_back(&mail);
    }
    Ok(())
  }

  pub async fn releases_all_of(self: &Arc<Self>, chat: ChatId) -> Result<(), Refusal> {
    let released = self.parts.chats.between().release(|_, file| file.chat == chat).await?;
    self.are_free(&released).await;
    Ok(())
  }

  pub async fn releases_for_the_person(self: &Arc<Self>, id: u64) -> Result<(), Refusal> {
    let released = self.parts.chats.between().release(|_, file| file.id == id).await?;
    for file in &released {
      let of = OfFile {
        file: file.path.clone(),
        at: since_1970(),
        now: FileNow::Released,
      };
      self.tells(file.chat, of.into()).await?;
    }
    self.are_free(&released).await;
    Ok(())
  }

  pub async fn are_free(self: &Arc<Self>, released: &[HeldFile]) {
    for file in released {
      for chat in &file.refused {
        let is_there = self.parts.chats.listed(*chat).await;
        if is_there.is_ok_and(|listed| !listed.put_away) {
          let of = OfFile {
            file: file.path.clone(),
            at: since_1970(),
            now: FileNow::Free,
          };
          if let Err(why) = self.tells(*chat, of.into()).await {
            tracing::warn!(why = why.told.sentence, chat, "a chat is not told that a file is free");
          }
        }
      }
    }
  }

  pub fn running(&self, chat: ChatId) -> u32 {
    let commands = self.commands.borrow().0.get(&chat).map_or(0, |tasks| running(tasks));
    commands + self.terminals.running(chat)
  }

  pub fn running_below(&self, chat: ChatId, folder: &Path) -> u32 {
    let commands = count_below(&self.commands.borrow().of(chat), folder);
    commands + self.terminals.running_below(folder, |other| other == chat)
  }

  /// Whichever chat has started them, but for `without`.
  pub fn all_running_below(&self, folder: &Path, without: &[ChatId]) -> u32 {
    if folder.as_os_str().is_empty() {
      return 0;
    }
    let commands = self.commands.borrow();
    let others = commands.0.iter().filter(|(chat, _)| !without.contains(chat));
    let commands: u32 = others.map(|(_, tasks)| count_below(tasks, folder)).sum();
    commands + self.terminals.running_below(folder, |chat| !without.contains(&chat))
  }

  pub fn helper_in(&self, worktree: &Path, without: &[ChatId]) -> Option<(ChatId, u32)> {
    if worktree.as_os_str().is_empty() {
      return None;
    }
    let rooms = self.places().into_iter().filter_map(|place| place.room());
    let rooms = rooms.filter(|room| !without.contains(&room.chat().id()));
    let mut found = rooms.filter_map(|room| Some((room.chat().id(), room.helpers().one_that_works_in(worktree)?)));
    found.next()
  }

  pub fn others_work_in(&self, worktree: &Path, chats: &[ChatId]) -> bool {
    self.helper_in(worktree, chats).is_some() || self.all_running_below(worktree, chats) > 0
  }

  pub fn there(&self, chat: ChatId) -> Option<Arc<Room>> {
    self.all().get(&chat)?.room()
  }

  pub fn works(&self) -> bool {
    let places = self.places();
    places.iter().filter_map(|place| place.room()).any(|room| room.works()) || self.terminals.run()
  }

  /// For good, and not only what the agents do: with the terminals of the person.
  pub async fn end_all(&self) {
    // What does not end is in the log by then.
    let _ = self.stop_all().await;
    self.terminals.ends_all().await;
  }

  /// Refused if a program of a terminal does not end, and everything else has stopped by then.
  pub async fn stop_all(&self) -> Result<(), Refusal> {
    let places = self.places();
    let stop = async |place: &Arc<Place>| {
      let _nobody = place.stop(What::Everything).await;
      place.room()?.tasks().terminals_not_ended()
    };
    let left: Vec<_> = join_all(places.iter().map(stop)).await.into_iter().flatten().collect();
    NotEnded::told_of_all(&left).map_or(Ok(()), |told| Err(refused(told)))
  }

  fn place(&self, chat: ChatId) -> Arc<Place> {
    self.all().entry(chat).or_default().clone()
  }

  /// Leaves no place behind in which no room was made: the chat may not even be there.
  fn clear(&self, chat: ChatId, place: &Arc<Place>) {
    let mut all = self.all();
    let is_it = all.get(&chat).is_some_and(|there| Arc::ptr_eq(there, place));
    // The list has it, and we do. Nobody else can get it now.
    if is_it && place.room().is_none() && Arc::strong_count(place) == 2 {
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

pub(super) fn busy() -> Refusal {
  refused(told!("worktree.busy"))
}

fn locked<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
  what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whoever stops the chat stops this like all others who begin something in it.
async fn go_on(chat: Arc<Chat>, place: Weak<Place>, still: Arc<Standstill>, gate: Gate) {
  while chat.follows().await {
    let pass = gate.enters_once_open().await;
    let Some(place) = place.upgrade() else { break };
    let given_up = place.given_up().clone();
    let begins = place.door.read().await;
    if still.while_it_lasts(|| chat.stands_still()) {
      continue;
    }
    if let Some(room) = place.room() {
      // Why one cannot go is told with it.
      let _ = room.go_on(&given_up).await;
      // The check can take an hour, and nobody else is to wait at the door for so long.
      drop((begins, pass));
      room.checks_goal(&given_up).await;
    }
  }
}

async fn hand_on(
  chat: ChatId,
  mut tasks: watch::Receiver<Vec<Task>>,
  to: watch::Sender<Commands>,
  servers: Arc<Servers>,
) {
  let mut hold = None;
  loop {
    let now = Arc::new(tasks.borrow_and_update().clone());
    match running(&now) {
      0 => hold = None,
      _ => _ = hold.get_or_insert_with(|| servers.hold(chat)),
    }
    to.send_modify(|all| _ = all.0.insert(chat, now));
    if tasks.changed().await.is_err() {
      break;
    }
  }
  to.send_modify(|all| _ = all.0.remove(&chat));
}

/// Nothing if only a cut title is known that can end with half a secret. The worktree then has the number of its chat.
fn name_of_worktree(listed: String, next: Option<Message>, called: Option<&Message>, cover: &Cover) -> String {
  let is_of_next = |message: &Message| listed.is_empty() || listed == title(message);
  let covered = |message: Message| {
    title(&Message {
      text: cover(message.text),
      ..message
    })
  };
  if let Some(message) = next.filter(is_of_next) {
    return covered(message);
  }
  match &*listed {
    "" => called.cloned().map(covered).unwrap_or_default(),
    cut if cut.ends_with('…') => String::new(),
    _ => cover(listed),
  }
}
