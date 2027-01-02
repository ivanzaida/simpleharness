use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::future::join_all;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Messages, Refusal};
use simpleharness_link::question::Who;
use simpleharness_link::serve::Window;
use simpleharness_link::terminal::{Answer, Look, Runs, Shell, Size, Terminal, TerminalId, Types, Wish};
use simpleharness_link::told;
use tokio::sync::watch;
use tokio::task::spawn_blocking;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

use super::refusal::refused;
use super::remembered;
use super::room::refusal::fault;
use super::room::{Parts, Room, kit};
use super::rooms::{Rooms, busy};
use super::worktrees::is_to_be_made;
use crate::store::Store;
use crate::tasks::{Task, Tasks};
use crate::terminal::keyboard::{NotTyped, Reached};
use crate::terminal::keys::Strokes;
use crate::terminal::live::{Leaves, Live, names};
use crate::terminal::screen::Passage;
use crate::terminal::{self, StartError, end_left, is_possible};

const LEFT: &str = "left by terminals";
const TRIES_AGAIN: Duration = Duration::from_secs(1);
/// Longer than an agent waits for what its keys have done, so that whoever types again and again is seen to do so all the time.
const SAYS_WHO_TYPES: Duration = Duration::from_secs(5);
/// A program that reads nothing can hold up what is typed for ever.
const TAKES_KEYS: Duration = Duration::from_secs(3);

type Left = Vec<(u32, u64)>;

pub type All = BTreeMap<ChatId, Terminal>;

pub struct Terminals {
  parts: Arc<Parts>,
  shell: Option<terminal::Shell>,
  leaves: Leaves,
  all: watch::Sender<All>,
  slots: Mutex<HashMap<ChatId, Slot>>,
  /// Of two who want something of the same terminal, one is done before the other begins.
  turns: Mutex<HashMap<ChatId, Arc<tokio::sync::Mutex<()>>>>,
  last: AtomicU64,
  typed: AtomicU64,
  lookers: Mutex<Vec<Arc<Looker>>>,
}

struct Looker {
  window: Window<Messages>,
  terminal: TerminalId,
  has_asked_anew: CancellationToken,
}

struct Looks<'a> {
  lookers: &'a Mutex<Vec<Arc<Looker>>>,
  looker: Arc<Looker>,
}

impl Drop for Looks<'_> {
  fn drop(&mut self) {
    locked(self.lookers).retain(|looker| !Arc::ptr_eq(looker, &self.looker));
  }
}

struct Slot {
  id: TerminalId,
  project: String,
  /// Also once its shell has ended, for the screen can still be read. `None` if it was never started.
  live: Option<Arc<Live>>,
  /// By it the last time that an agent has typed is known. No other slot has the same, for a terminal can come back.
  typed: u64,
  _follower: Option<AbortOnDropHandle<()>>,
}

impl Terminals {
  pub fn new(parts: Arc<Parts>, store: Arc<Store>, shell: Option<terminal::Shell>) -> Arc<Self> {
    // Two that end at the same time must not forget each other.
    let writes = Arc::new(tokio::sync::Mutex::new(()));
    let leaves: Leaves = Arc::new(move |left| {
      let (store, writes) = (store.clone(), writes.clone());
      Box::pin(async move {
        let _one = writes.lock().await;
        let known = remembered::find::<Left>(&store, LEFT).await;
        let mut all = known.ok().flatten().unwrap_or_default();
        all.extend(left);
        all.sort_unstable();
        all.dedup();
        keep(&store, &all).await;
      })
    });
    Arc::new(Self {
      parts,
      shell,
      leaves,
      all: watch::Sender::default(),
      slots: Mutex::default(),
      turns: Mutex::default(),
      last: AtomicU64::new(0),
      typed: AtomicU64::new(0),
      lookers: Mutex::default(),
    })
  }

  pub fn follow(&self) -> watch::Receiver<All> {
    self.all.subscribe()
  }

  /// What is typed gets there in the order of the calls, for it waits for nothing.
  pub async fn wish(self: &Arc<Self>, rooms: &Arc<Rooms>, chat: ChatId, wish: Wish) -> Result<Answer, Refusal> {
    if !is_possible() {
      return Err(refused(told!("terminal.not_here")));
    }
    match wish {
      Wish::Type { terminal, input } => Ok(self.done(chat, terminal, |live| live.types(input))),
      Wish::SayWhatRuns(terminal) => Ok(self.says_what_runs(chat, terminal).await),
      Wish::Resize { terminal, size } => {
        let Some(live) = self.live(chat, terminal) else {
          return Ok(Answer::Gone);
        };
        live.resize(size).await;
        Ok(Answer::Done)
      }
      Wish::TakeOver(terminal) => Ok(self.lets(chat, terminal, Types::OnlyThePerson)),
      Wish::GiveBack(terminal) => Ok(self.lets(chat, terminal, Types::All)),
      wish => {
        // To its end, also if the window that has asked goes away meanwhile: half of it would leave a shell that nobody has.
        let (this, rooms) = (self.clone(), rooms.clone());
        let changed = tokio::spawn(async move { this.change(&rooms, chat, wish).await });
        changed.await.map_err(|_| fault())?
      }
    }
  }

  async fn change(self: &Arc<Self>, rooms: &Arc<Rooms>, chat: ChatId, wish: Wish) -> Result<Answer, Refusal> {
    match wish {
      Wish::Open(size) => {
        let _door = rooms.door_of_terminal(chat).await?;
        let _turn = self.turn(chat).await;
        self.open(chat, size).await.map(opened)
      }
      Wish::Close {
        terminal,
        even_if_it_runs,
      } => self.close(chat, terminal, even_if_it_runs).await,
      Wish::ToBackground { terminal, closes } => {
        let mut answer = Answer::Gone;
        let moves = async |room: &Room, _: &CancellationToken| {
          answer = self.to_background(chat, terminal, closes, room.tasks()).await?;
          Ok(())
        };
        rooms.enter_from_terminal(chat, moves).await?;
        Ok(answer)
      }
      Wish::BringBack { task, size } => {
        let _door = rooms.door_of_terminal(chat).await?;
        match rooms.there(chat) {
          Some(room) => self.bring_back(chat, task, size, room.tasks()).await,
          None => Ok(Answer::Gone),
        }
      }
      _ => Err(fault()),
    }
  }

  async fn says_what_runs(&self, chat: ChatId, terminal: TerminalId) -> Answer {
    match self.live(chat, terminal) {
      Some(live) if self.works(chat) => Answer::Runs(live.looks().await),
      _ if self.is_there(chat, terminal) => Answer::Runs(Runs::Nothing),
      _ => Answer::Gone,
    }
  }

  pub async fn look(&self, window: &Window<Messages>, chat: ChatId, look: Look) -> Answer {
    let Some(live) = self.live(chat, look.terminal) else {
      return Answer::Gone;
    };
    let looks = self.looks_from(window, look.terminal);
    let mut all = self.follow();
    let is_gone = all.wait_for(|all| all.get(&chat).is_none_or(|now| now.id != look.terminal));
    tokio::select! {
      view = live.view(look) => Answer::View(Box::new(view)),
      // Two can overtake each other, and then somebody still waits for this one.
      view = async {
        looks.looker.has_asked_anew.cancelled().await;
        live.view(Look { seen: None, ..look }).await
      } => Answer::View(Box::new(view)),
      _ = is_gone => Answer::Gone,
    }
  }

  /// Who gives up an answer tells nobody, and would leave one waiting here with each line that they scroll.
  fn looks_from(&self, window: &Window<Messages>, terminal: TerminalId) -> Looks<'_> {
    let looker = Arc::new(Looker {
      window: window.clone(),
      terminal,
      has_asked_anew: CancellationToken::new(),
    });
    let mut lookers = locked(&self.lookers);
    let before = lookers.iter().filter(|before| before.terminal == terminal);
    before
      .filter(|before| before.window.is(window))
      .for_each(|before| before.has_asked_anew.cancel());
    lookers.push(looker.clone());
    drop(lookers);
    Looks {
      lookers: &self.lookers,
      looker,
    }
  }

  async fn open(self: &Arc<Self>, chat: ChatId, size: Size) -> Result<Terminal, Refusal> {
    let there = self.shown(chat);
    if let Some((there, live)) = there.zip(self.any_live(chat)) {
      if matches!(there.shell, Shell::Works(_)) && !live.is_shell_over() {
        live.resize(size).await;
        return Ok(self.shown(chat).unwrap_or(there));
      }
      self.ends(chat, &live).await?;
    }
    let listed = self.parts.chats.listed(chat).await?;
    let folder = kit::folder_of(&listed).to_owned();
    if is_to_be_made(&listed) {
      let why = told!("terminal.no_worktree_yet");
      let id = self.number();
      return Ok(self.stands(chat, id, &listed.project, folder, Shell::NotStarted(why.whole())));
    }
    self.begin(chat, &listed.project, folder, size).await
  }

  async fn begin(
    self: &Arc<Self>,
    chat: ChatId,
    project: &str,
    folder: String,
    size: Size,
  ) -> Result<Terminal, Refusal> {
    let id = self.number();
    let (shell, leaves, there) = (self.shell.clone(), self.leaves.clone(), folder.clone());
    let started = spawn_blocking(move || Live::start(id, shell, &there, size, leaves));
    let shell = match started.await.map_err(|_| fault())? {
      Ok(live) => return Ok(self.takes(chat, project, live)),
      Err(StartError::FolderGone) => Shell::FolderGone,
      Err(StartError::Failed(why)) => Shell::NotStarted(why),
      Err(StartError::NotHere) => return Err(refused(told!("terminal.not_here"))),
    };
    Ok(self.stands(chat, id, project, folder, shell))
  }

  fn number(&self) -> TerminalId {
    self.last.fetch_add(1, Ordering::Relaxed) + 1
  }

  fn stands(&self, chat: ChatId, id: TerminalId, project: &str, folder: String, shell: Shell) -> Terminal {
    let terminal = Terminal {
      id,
      folder,
      shell,
      types: Types::default(),
    };
    let slot = Slot {
      id,
      project: project.into(),
      live: None,
      typed: 0,
      _follower: None,
    };
    self.puts(chat, slot, terminal)
  }

  fn takes(self: &Arc<Self>, chat: ChatId, project: &str, live: Arc<Live>) -> Terminal {
    let terminal = Terminal {
      id: live.id,
      folder: live.folder.clone(),
      shell: Shell::Works(live.runs().borrow().clone()),
      types: live.who_types(),
    };
    let follower = tokio::spawn(follow(self.all.clone(), chat, live.clone()));
    let slot = Slot {
      id: live.id,
      project: project.into(),
      live: Some(live),
      typed: 0,
      _follower: Some(AbortOnDropHandle::new(follower)),
    };
    self.puts(chat, slot, terminal)
  }

  fn puts(&self, chat: ChatId, slot: Slot, terminal: Terminal) -> Terminal {
    let before = self.slots().insert(chat, slot);
    self.all.send_modify(|all| _ = all.insert(chat, terminal.clone()));
    drop(before);
    terminal
  }

  fn leaves(&self, chat: ChatId) {
    let before = self.slots().remove(&chat);
    self.all.send_modify(|all| _ = all.remove(&chat));
    drop(before);
  }

  async fn close(&self, chat: ChatId, terminal: TerminalId, even_if_it_runs: bool) -> Result<Answer, Refusal> {
    let _turn = self.turn(chat).await;
    if !self.is_there(chat, terminal) {
      return Ok(Answer::Gone);
    }
    if let Some(live) = self.any_live(chat) {
      let runs = live.looks().await;
      if !even_if_it_runs && runs != Runs::Nothing && self.works(chat) {
        return Ok(Answer::StillRuns(runs));
      }
      self.ends(chat, &live).await?;
    }
    self.leaves(chat);
    Ok(Answer::Done)
  }

  async fn to_background(
    self: &Arc<Self>,
    chat: ChatId,
    terminal: TerminalId,
    closes: bool,
    tasks: &Tasks,
  ) -> Result<Answer, Refusal> {
    let _turn = self.turn(chat).await;
    let (Some(live), true) = (self.live(chat, terminal), self.works(chat)) else {
      return Ok(Answer::Gone);
    };
    let Some(_move) = live.moves() else {
      return Ok(Answer::Gone);
    };
    let runs = live.looks().await;
    if runs == Runs::Nothing {
      return Ok(Answer::InBackground {
        task: None,
        begun: None,
        begins: None,
      });
    }
    let project = self.project(chat);
    let task = moves_to(tasks, &live, &runs).await?;
    // From here on the task has it, and nobody follows it here any more.
    self.leaves_to_task(chat, closes);
    if !closes && let Err(why) = self.begin(chat, &project, live.folder.clone(), live.size()).await {
      self.leaves(chat);
      return Err(why);
    }
    let begins = (!closes).then(|| self.shown(chat).ok_or_else(fault)).transpose()?;
    Ok(Answer::InBackground {
      task: Some(task.id),
      begun: Some(task.begun),
      begins: begins.map(Box::new),
    })
  }

  async fn bring_back(self: &Arc<Self>, chat: ChatId, task: u32, size: Size, tasks: &Tasks) -> Result<Answer, Refusal> {
    let _turn = self.turn(chat).await;
    let Some(comes) = tasks.terminal_of(task) else {
      return Ok(Answer::Gone);
    };
    // Without it the task is about to be over.
    let Some(_move) = comes.moves() else {
      return Ok(Answer::Gone);
    };
    let project = self.parts.chats.listed(chat).await?.project;
    let goes = self.any_live(chat);
    let mut goes_on = goes.as_ref().filter(|_| self.works(chat)).and_then(Live::moves);
    if let Some(goes) = goes {
      let runs = goes.looks().await;
      if goes_on.is_some() && runs != Runs::Nothing {
        moves_to(tasks, &goes, &runs).await?;
      } else {
        drop(goes_on.take());
        self.ends(chat, &goes).await?;
      }
    }
    tasks.gives_back(task);
    comes.is_back();
    self.takes(chat, &project, comes.clone());
    comes.resize(size).await;
    let terminal = self.shown(chat).ok_or_else(fault)?;
    Ok(opened(terminal))
  }

  /// Before the next one begins nobody is told that the chat has none.
  fn leaves_to_task(&self, chat: ChatId, closes: bool) {
    match closes {
      true => self.leaves(chat),
      false => {
        let before = self.slots().remove(&chat);
        drop(before);
      }
    }
  }

  async fn ends(&self, chat: ChatId, live: &Live) -> Result<(), Refusal> {
    live.ends().await.map_err(|left| {
      tracing::warn!(chat, "a terminal is still there, for something in it does not end");
      not_ended(&names(&left))
    })
  }

  pub async fn ends_of(&self, chat: ChatId) -> Result<(), Refusal> {
    let _turn = self.turn(chat).await;
    if let Some(live) = self.any_live(chat) {
      self.ends(chat, &live).await?;
    }
    self.leaves(chat);
    Ok(())
  }

  pub async fn ends_all(&self) {
    let all: Vec<_> = self.slots().keys().copied().collect();
    self.ends_these(all).await;
  }

  pub async fn ends_all_in(&self, project: &str) {
    let of_it = {
      let all = self.slots();
      let of_it = all.iter().filter(|(_, slot)| slot.project == project);
      of_it.map(|(chat, _)| *chat).collect()
    };
    self.ends_these(of_it).await;
  }

  async fn ends_these(&self, chats: Vec<ChatId>) {
    // What does not end is in the log by then, and the next runner tries it again.
    join_all(chats.into_iter().map(|chat| self.ends_of(chat))).await;
  }

  /// Nothing but shells that wait may be there. They end, for a folder in which one works cannot be removed.
  pub async fn empties(&self, folder: &Path) -> Result<(), Refusal> {
    for chat in self.below(folder) {
      let _turn = self.turn(chat).await;
      if let Some(live) = self.any_live(chat) {
        if self.works(chat) && live.looks().await != Runs::Nothing {
          return Err(busy());
        }
        self.ends(chat, &live).await?;
      }
      self.leaves(chat);
    }
    Ok(())
  }

  pub fn running_below(&self, folder: &Path, counts: impl Fn(ChatId) -> bool) -> u32 {
    let chats = self.below(folder);
    let all = self.all.borrow();
    let of_them = chats.iter().filter(|chat| counts(**chat));
    of_them.filter_map(|chat| all.get(chat)).map(Terminal::running).sum()
  }

  pub fn running(&self, chat: ChatId) -> u32 {
    self.all.borrow().get(&chat).map_or(0, Terminal::running)
  }

  pub fn run(&self) -> bool {
    self.all.borrow().values().any(|terminal| terminal.running() > 0)
  }

  fn below(&self, folder: &Path) -> Vec<ChatId> {
    let small = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
    if folder.as_os_str().is_empty() {
      return Vec::new();
    }
    let folder = small(folder);
    let all = self.all.borrow();
    let below = all
      .iter()
      .filter(|(_, terminal)| small(terminal.folder.as_ref()).starts_with(&folder));
    below.map(|(chat, _)| *chat).collect()
  }

  fn done(&self, chat: ChatId, terminal: TerminalId, does: impl FnOnce(&Live)) -> Answer {
    match self.live(chat, terminal) {
      Some(live) => {
        does(&live);
        Answer::Done
      }
      None => Answer::Gone,
    }
  }

  fn lets(&self, chat: ChatId, terminal: TerminalId, types: Types) -> Answer {
    // Held to the end, or the terminal could go to the background between the two and come back without it.
    let slots = self.slots();
    let Some(slot) = slots.get(&chat).filter(|slot| slot.id == terminal) else {
      return Answer::Gone;
    };
    if let Some(live) = &slot.live {
      live.lets(&types);
    }
    self.says_who_types(chat, terminal, types);
    Answer::Done
  }

  fn says_who_types(&self, chat: ChatId, terminal: TerminalId, types: Types) {
    self.all.send_if_modified(|all| {
      let there = all.get_mut(&chat).filter(|there| there.id == terminal);
      let Some(there) = there.filter(|there| there.types != types) else {
        return false;
      };
      there.types = types;
      true
    });
  }

  pub async fn reads(&self, chat: ChatId, terminal: TerminalId, lines: Option<usize>) -> Option<Passage> {
    Some(self.live(chat, terminal)?.reads(lines).await)
  }

  pub async fn types_for(
    self: &Arc<Self>,
    chat: ChatId,
    terminal: TerminalId,
    who: Who,
    strokes: &Strokes,
  ) -> Result<Option<Passage>, NotTyped> {
    let (live, changes, arrives) = {
      // Held until it waits to be typed, so that "Take over" finds all that an agent was allowed.
      let mut slots = self.slots();
      let slot = slots.get_mut(&chat).filter(|slot| slot.id == terminal);
      let slot = slot.ok_or(NotTyped::Gone)?;
      let live = slot.live.clone().ok_or(NotTyped::Ended)?;
      if live.who_types() == Types::OnlyThePerson {
        return Err(NotTyped::TakenOver(Reached::Nothing));
      }
      if live.is_shell_over() {
        return Err(NotTyped::Ended);
      }
      let changes = live.changes();
      let arrives = live.presses(strokes)?;
      self.agent_types(chat, slot, who.clone());
      (live, changes, arrives)
    };
    arrives.within(TAKES_KEYS).await?;
    if let Some(slot) = self.slots().get_mut(&chat).filter(|slot| slot.id == terminal)
      && live.who_types() != Types::OnlyThePerson
    {
      self.agent_types(chat, slot, who);
    }
    live.until_quiet(changes).await;
    Ok(match self.is_there(chat, terminal) {
      true => Some(live.reads(None).await),
      false => None,
    })
  }

  fn agent_types(self: &Arc<Self>, chat: ChatId, slot: &mut Slot, who: Who) {
    let (terminal, typed) = (slot.id, self.typed.fetch_add(1, Ordering::Relaxed) + 1);
    slot.typed = typed;
    self.says_who_types(chat, terminal, Types::Agent(who));
    let this = Arc::downgrade(self);
    tokio::spawn(async move {
      sleep(SAYS_WHO_TYPES).await;
      if let Some(this) = this.upgrade() {
        this.has_typed(chat, terminal, typed);
      }
    });
  }

  fn has_typed(&self, chat: ChatId, terminal: TerminalId, typed: u64) {
    let slots = self.slots();
    let is_last = slots
      .get(&chat)
      .is_some_and(|slot| slot.id == terminal && slot.typed == typed);
    let is_shown = |there: Terminal| matches!(there.types, Types::Agent(_));
    if is_last && self.shown(chat).is_some_and(is_shown) {
      self.says_who_types(chat, terminal, Types::All);
    }
  }

  async fn turn(&self, chat: ChatId) -> tokio::sync::OwnedMutexGuard<()> {
    let turn = locked(&self.turns).entry(chat).or_default().clone();
    turn.lock_owned().await
  }

  fn is_there(&self, chat: ChatId, terminal: TerminalId) -> bool {
    self.slots().get(&chat).is_some_and(|slot| slot.id == terminal)
  }

  fn live(&self, chat: ChatId, terminal: TerminalId) -> Option<Arc<Live>> {
    let slots = self.slots();
    slots.get(&chat).filter(|slot| slot.id == terminal)?.live.clone()
  }

  fn any_live(&self, chat: ChatId) -> Option<Arc<Live>> {
    self.slots().get(&chat)?.live.clone()
  }

  fn project(&self, chat: ChatId) -> String {
    let slots = self.slots();
    slots.get(&chat).map(|slot| slot.project.clone()).unwrap_or_default()
  }

  pub fn shown(&self, chat: ChatId) -> Option<Terminal> {
    self.all.borrow().get(&chat).cloned()
  }

  fn works(&self, chat: ChatId) -> bool {
    self
      .shown(chat)
      .is_some_and(|terminal| matches!(terminal.shell, Shell::Works(_)))
  }

  fn slots(&self) -> MutexGuard<'_, HashMap<ChatId, Slot>> {
    locked(&self.slots)
  }
}

async fn moves_to(tasks: &Tasks, live: &Arc<Live>, runs: &Runs) -> Result<Task, Refusal> {
  live.goes_to_background();
  tasks.takes_in(live.clone(), runs).await.map_err(|why| {
    live.is_back();
    refused(told!("terminal.no_output", why = &why))
  })
}

fn opened(terminal: Terminal) -> Answer {
  Answer::Opened(Box::new(terminal))
}

pub(super) fn not_ended(names: &str) -> Refusal {
  refused(match names.is_empty() {
    true => told!("terminal.not_ended_unknown"),
    false => told!("terminal.not_ended", programs = names),
  })
}

async fn follow(all: watch::Sender<All>, chat: ChatId, live: Arc<Live>) {
  let says = |shell: Shell| {
    all.send_if_modified(|all| {
      let there = all.get_mut(&chat).filter(|there| there.id == live.id);
      let Some(there) = there.filter(|there| there.shell != shell) else {
        return false;
      };
      there.shell = shell;
      true
    })
  };
  let mut runs = live.runs();
  let code = loop {
    let now = runs.borrow_and_update().clone();
    says(Shell::Works(now));
    tokio::select! {
      code = live.shell_ended() => break code,
      _ = runs.changed() => {}
    }
  };
  while live.ends().await.is_err() {
    says(Shell::Works(live.looks().await));
    sleep(TRIES_AGAIN).await;
  }
  says(Shell::Ended(code));
}

pub async fn ends_what_was_left(store: Arc<Store>) {
  let left = match remembered::find::<Left>(&store, LEFT).await {
    Ok(Some(left)) if !left.is_empty() => left,
    Ok(_) => return,
    Err(error) => return tracing::warn!(%error, "what terminals have left is not known"),
  };
  let ends = move || {
    left
      .into_iter()
      .filter(|(number, since)| !end_left(*number, *since))
      .collect()
  };
  let left: Left = spawn_blocking(ends).await.unwrap_or_default();
  if !left.is_empty() {
    tracing::error!(count = left.len(), "programs of an earlier terminal still do not end");
  }
  keep(&store, &left).await;
}

async fn keep(store: &Store, left: &Left) {
  let kept = match serde_json::to_string(left) {
    Ok(json) => remembered::keep(store, LEFT, json).await,
    Err(error) => return tracing::error!(%error, "what a terminal has left is not remembered"),
  };
  if let Err(error) = kept {
    tracing::error!(%error, "what a terminal has left is not remembered");
  }
}

fn locked<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
  what.lock().unwrap_or_else(PoisonError::into_inner)
}
