//! Where the person is: which page they see, what stands beside it, and what lies over it.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lurq::core::Signal;
use serde::{Deserialize, Serialize};
use simpleharness_link::chat::{ChatId, Picture};
use simpleharness_link::project::Folder;
use simpleharness_link::turn::Image;

use crate::signals::set;

/// What the window shows in its middle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Place {
  /// A chat that has not begun, in a project. Without one the first project is meant.
  NewChat {
    project: Option<String>,
  },
  Chat(ChatId),
  Settings(Page),
}

/// A page of the settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Page {
  General,
  Agents,
  Servers,
  /// Of the project with this folder.
  Project(String),
}

/// Which chat gets another name, and where the field for it stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Renaming {
  pub chat: ChatId,
  pub at: NamedAt,
}

/// The two places where the name of a chat stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NamedAt {
  TitleBar,
  Sidebar,
}

/// The page that is shown, and the way back.
#[derive(Clone)]
pub struct Places(Arc<PlacesInner>);

struct PlacesInner {
  now: Signal<Place>,
  leads: Signal<Leads>,
  trail: Mutex<Trail>,
  message_box: Signal<u64>,
  renaming: Signal<Option<Renaming>>,
  in_front: Signal<bool>,
}

/// Whether there is something to go back or forward to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Leads {
  pub back: bool,
  pub forward: bool,
}

/// What was shown before, the last one last, and what one came back from, the next one last.
#[derive(Default)]
struct Trail {
  back: Vec<Place>,
  forward: Vec<Place>,
}

/// So many places are kept to go back to.
const TRAIL: usize = 100;

impl Places {
  pub fn new(at: Place) -> Self {
    Self(Arc::new(PlacesInner {
      now: Signal::new(at),
      leads: Signal::new(Leads::default()),
      trail: Mutex::default(),
      message_box: Signal::new(1),
      renaming: Signal::new(None),
      in_front: Signal::new(true),
    }))
  }

  pub fn now(&self) -> &Signal<Place> {
    &self.0.now
  }

  pub fn leads(&self) -> &Signal<Leads> {
    &self.0.leads
  }

  /// Whoever asks for the focus of the message box adds one here. The box takes the focus when it sees another number than
  /// the last one it knew, also one from before it was there.
  pub fn message_box(&self) -> &Signal<u64> {
    &self.0.message_box
  }

  pub fn to_message_box(&self) {
    self.0.message_box.update(|asked| *asked += 1);
  }

  pub fn renaming(&self) -> &Signal<Option<Renaming>> {
    &self.0.renaming
  }

  /// Whether the window is in front of the others. What comes while it is not, nobody has seen.
  pub fn in_front(&self) -> &Signal<bool> {
    &self.0.in_front
  }

  /// Shows a page. In a chat, and in a new one, the person can write at once.
  pub fn go(&self, to: Place) {
    if self.0.now.with_untracked(|now| *now != to) {
      let mut trail = self.trail();
      trail.forward.clear();
      trail.back.push(self.0.now.get_untracked());
      let many = trail.back.len();
      trail.back.drain(..many.saturating_sub(TRAIL));
      drop(trail);
      self.show(to.clone());
    }
    if !matches!(to, Place::Settings(_)) {
      self.to_message_box();
    }
  }

  pub fn back(&self) {
    self.step(|trail| (&mut trail.back, &mut trail.forward));
  }

  pub fn forward(&self) {
    self.step(|trail| (&mut trail.forward, &mut trail.back));
  }

  fn step(&self, sides: impl FnOnce(&mut Trail) -> (&mut Vec<Place>, &mut Vec<Place>)) {
    let mut trail = self.trail();
    let (from, to) = sides(&mut trail);
    let Some(next) = from.pop() else { return };
    to.push(self.0.now.get_untracked());
    drop(trail);
    self.show(next);
  }

  /// Takes places that are gone out of back and forward. If the page that is shown is one of them, the person is where they
  /// were before it, else in a new chat.
  pub fn forget(&self, gone: impl Fn(&Place) -> bool) {
    let mut trail = self.trail();
    let Trail { back, forward } = &mut *trail;
    let mut now = self.0.now.get_untracked();
    for side in [&mut *back, &mut *forward] {
      side.retain(|place| !gone(place));
      side.dedup();
    }
    let was = now.clone();
    if gone(&now) {
      now = back.pop().unwrap_or(Place::NewChat { project: None });
    }
    // What stood on both sides of a place that is gone is one page now.
    for side in [back, forward] {
      while side.last() == Some(&now) {
        side.pop();
      }
    }
    drop(trail);
    if self
      .0
      .renaming
      .with_untracked(|renaming| renaming.is_some_and(|renaming| gone(&Place::Chat(renaming.chat))))
    {
      self.0.renaming.set(None);
    }
    if now == was {
      self.say_leads();
    } else {
      self.show(now);
      self.to_message_box();
    }
  }

  /// A page has become another one, and going back leads to that: a new chat that has begun, or one that could not begin. Of
  /// new chats only the last one is meant, for each was one of its own.
  pub fn becomes(&self, from: &Place, to: &Place) {
    let every = matches!(from, Place::Chat(_));
    let shown = self.0.now.with_untracked(|now| now == from);
    let mut trail = self.trail();
    let Trail { back, forward } = &mut *trail;
    let same = back.iter_mut().rev().chain(forward.iter_mut().rev());
    let many = if every { usize::MAX } else { usize::from(!shown) };
    for place in same.filter(|place| *place == from).take(many) {
      *place = to.clone();
    }
    drop(trail);
    if shown {
      self.show(to.clone());
    }
  }

  fn show(&self, place: Place) {
    self.0.now.set(place);
    self.say_leads();
  }

  fn say_leads(&self) {
    let trail = self.trail();
    let leads = Leads {
      back: !trail.back.is_empty(),
      forward: !trail.forward.is_empty(),
    };
    drop(trail);
    set(&self.0.leads, leads);
  }

  fn trail(&self) -> MutexGuard<'_, Trail> {
    self.0.trail.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

/// Something that needs the room beside the chat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pane {
  /// What was changed in this chat, with this file chosen.
  Changes { file: Option<String> },
  /// What an agent wants to change, and has asked about with this question.
  Proposed { question: u64 },
  /// A file of the project.
  File { path: String },
  /// The helpers of this chat, with this one chosen.
  Helpers { helper: Option<u32> },
  /// The commands in the background, with this one chosen.
  Tasks { task: Option<u32> },
}

impl Pane {
  /// Whether both are the same pane, whatever is chosen in it.
  pub fn is_like(&self, other: &Self) -> bool {
    std::mem::discriminant(self) == std::mem::discriminant(other)
  }

  /// The same pane for another chat. One that shows something of its chat alone is not there.
  fn elsewhere(&self) -> Option<Self> {
    match self {
      Self::Changes { .. } => Some(Self::Changes { file: None }),
      Self::Helpers { .. } => Some(Self::Helpers { helper: None }),
      Self::Tasks { .. } => Some(Self::Tasks { task: None }),
      Self::File { .. } | Self::Proposed { .. } => None,
    }
  }
}

/// A pane that is open.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OpenPane {
  pub pane: Pane,
  /// It stays when another one is opened, and in every chat.
  pub pinned: bool,
}

/// What the person sees of a proposed change right now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Proposal {
  pub question: u64,
  /// A line is so long that it is cut, and nobody has opened it yet.
  pub cut: bool,
}

/// What fits beside the chat. `frame/room.rs` finds it out, and it changes nothing of what the person has opened: when the
/// window gets wide again, all of that is back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
  pub sidebar: bool,
  pub details: bool,
  /// Whether a pane stands beside the chat. Else it lies over it.
  pub pane: bool,
}

impl Default for Room {
  fn default() -> Self {
    Self {
      sidebar: true,
      details: true,
      pane: true,
    }
  }
}

/// What stands beside the page: the sidebar and the details as the person has left them, and the panes.
#[derive(Clone)]
pub struct Side(Arc<SideInner>);

struct SideInner {
  sidebar: Signal<bool>,
  details: Signal<bool>,
  panes: Signal<Arc<[OpenPane]>>,
  shown: Signal<Option<Proposal>>,
  room: Signal<Room>,
  kept: Mutex<Kept>,
}

/// What is not on the screen.
#[derive(Default)]
struct Kept {
  /// The panes of each chat that were open when the person left it.
  of_chats: HashMap<u64, Vec<OpenPane>>,
  /// What was open before a proposed change came up.
  under: Option<Vec<OpenPane>>,
}

/// So many panes at once: more would leave none of them room.
const PANES: usize = 2;

impl Default for Side {
  fn default() -> Self {
    Self(Arc::new(SideInner {
      sidebar: Signal::new(true),
      details: Signal::new(true),
      panes: Signal::new(Arc::default()),
      shown: Signal::new(None),
      room: Signal::new(Room::default()),
      kept: Mutex::default(),
    }))
  }
}

impl Side {
  /// Whether the person wants the sidebar. Whether it fits is in `room`.
  pub fn sidebar(&self) -> &Signal<bool> {
    &self.0.sidebar
  }

  /// Whether the person wants the details. A pane takes their place while it is open.
  pub fn details(&self) -> &Signal<bool> {
    &self.0.details
  }

  /// From top to bottom.
  pub fn panes(&self) -> &Signal<Arc<[OpenPane]>> {
    &self.0.panes
  }

  /// The proposed change that is on the screen as a whole, as far as it is not cut. The pane for it says so, and only then
  /// can it be allowed.
  pub fn shown(&self) -> &Signal<Option<Proposal>> {
    &self.0.shown
  }

  pub fn room(&self) -> &Signal<Room> {
    &self.0.room
  }

  /// Opens a pane, in place of the one that is open or below it if that is pinned. One of its kind that is open already
  /// shows what was chosen now.
  pub fn open(&self, pane: Pane) {
    let mut panes = self.0.panes.get_untracked().to_vec();
    if let Pane::Proposed { .. } = pane {
      let mut kept = self.kept();
      kept.under.get_or_insert_with(|| panes.clone());
    }
    if let Some(same) = panes.iter_mut().find(|open| open.pane.is_like(&pane)) {
      same.pane = pane;
    } else {
      panes.retain(|open| open.pinned);
      panes.truncate(PANES - 1);
      panes.push(OpenPane { pane, pinned: false });
    }
    self.put(panes);
  }

  /// Closes a pane, whatever is chosen in it. After a proposed change what was open before it comes back.
  pub fn close(&self, pane: &Pane) {
    let mut panes = self.0.panes.get_untracked().to_vec();
    let many = panes.len();
    panes.retain(|open| !open.pane.is_like(pane));
    if panes.len() == many {
      return;
    }
    if let Pane::Proposed { .. } = pane
      && let Some(under) = self.kept().under.take()
    {
      panes = under;
    }
    self.put(panes);
  }

  /// Pins a pane, or lets it go again. A proposed change goes with its question and cannot be pinned.
  pub fn pin(&self, pane: &Pane, pinned: bool) {
    let mut panes = self.0.panes.get_untracked().to_vec();
    let found = panes.iter_mut().find(|open| open.pane.is_like(pane));
    if let Some(open) = found.filter(|open| !matches!(open.pane, Pane::Proposed { .. })) {
      open.pinned = pinned;
    }
    self.put(panes);
  }

  /// Whether a pane like this is open: for a button that opens it, and a step whose pane it is.
  pub fn is_open(&self, pane: &Pane) -> bool {
    self
      .0
      .panes
      .with(|panes| panes.iter().any(|open| open.pane.is_like(pane)))
  }

  /// The person has gone from one chat to another, by the numbers the window has for them. Each has its own panes. The
  /// pinned ones are there in every chat.
  pub(crate) fn turn(&self, from: u64, to: u64) {
    let mut kept = self.kept();
    let panes = match kept.under.take() {
      Some(under) => under,
      None => self.0.panes.get_untracked().to_vec(),
    };
    let mut now: Vec<OpenPane> = panes
      .iter()
      .filter(|open| open.pinned)
      .filter_map(|open| {
        let pane = open.pane.elsewhere()?;
        Some(OpenPane { pane, pinned: true })
      })
      .collect();
    let own = panes
      .into_iter()
      .filter(|open| !open.pinned || open.pane.elsewhere().is_none())
      .collect();
    kept.of_chats.insert(from, own);
    for open in kept.of_chats.remove(&to).unwrap_or_default() {
      if now.len() < PANES && !now.iter().any(|other| other.pane.is_like(&open.pane)) {
        now.push(open);
      }
    }
    drop(kept);
    self.put(now);
  }

  /// Takes a proposed change away whose question is no longer open.
  pub(crate) fn asked(&self, is_open: impl Fn(u64) -> bool) {
    let gone = self.0.panes.with_untracked(|panes| {
      let mut proposed = panes.iter().map(|open| &open.pane);
      proposed
        .find(|pane| matches!(pane, Pane::Proposed { question } if !is_open(*question)))
        .cloned()
    });
    if let Some(pane) = gone {
      self.close(&pane);
    }
  }

  /// The pinned ones, for the next start of the window. Reads a signal.
  pub fn pinned(&self) -> Vec<OpenPane> {
    let panes = self.0.panes.get();
    let pinned = panes.iter().filter(|open| open.pinned);
    pinned
      .filter_map(|open| {
        let pane = open.pane.elsewhere()?;
        Some(OpenPane { pane, pinned: true })
      })
      .collect()
  }

  /// Opens these and no others, as after a start.
  pub fn put(&self, panes: Vec<OpenPane>) {
    set(&self.0.panes, panes.into());
  }

  fn kept(&self) -> MutexGuard<'_, Kept> {
    self.0.kept.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

/// Something that lies over the window until the person is done with it.
#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
  /// Whether a whole drive, or the person's own folder, is to be a project or one that a project trusts.
  Folder {
    folder: Folder,
    /// The project that is to trust it. Else it becomes a project itself.
    trusted_by: Option<String>,
  },
  RemoveProject {
    project: String,
  },
  Search,
  DeleteChat {
    chat: ChatId,
  },
  /// Pictures over the whole window, beginning with this one.
  Picture {
    pictures: Arc<[Seen]>,
    at: usize,
  },
  RemoveAccount {
    account: String,
  },
  /// Another account, for this agent if it was asked for there.
  AddAccount {
    agent: Option<String>,
  },
  /// The key of an account that is there: its first one, or another one.
  Key {
    account: String,
  },
  /// The first key of DeepSeek, which makes its first account.
  DeepSeekKey,
  AddApi,
  EditApi {
    name: String,
  },
  RemoveServer {
    server: String,
  },
  /// A server that is there, or a new one.
  Server {
    server: Option<String>,
  },
  /// The window is to be closed while something is at work.
  Closing,
}

/// A picture that can be opened over the window.
#[derive(Clone, Debug, PartialEq)]
pub enum Seen {
  /// One that the runner keeps with a chat.
  Kept { chat: ChatId, picture: Picture },
  /// One that is about to be sent.
  Attached(Image),
}

/// A dialog that is open. It is closed by whoever has this.
#[derive(Clone)]
pub struct Opened {
  number: u64,
  dialog: Dialog,
  open: Signal<bool>,
}

impl Opened {
  pub fn number(&self) -> u64 {
    self.number
  }

  pub fn dialog(&self) -> &Dialog {
    &self.dialog
  }

  /// What lurq closes when the person presses Esc or the cross.
  pub fn open(&self) -> &Signal<bool> {
    &self.open
  }
}

impl PartialEq for Opened {
  fn eq(&self, other: &Self) -> bool {
    self.number == other.number
  }
}

/// What lies over the window. One at a time, but for the question before the window is closed: it comes over a dialog in
/// which somebody has typed.
#[derive(Clone)]
pub struct Dialogs(Arc<DialogsInner>);

struct DialogsInner {
  open: Signal<Arc<[Opened]>>,
  next: AtomicU64,
}

impl Default for Dialogs {
  fn default() -> Self {
    Self(Arc::new(DialogsInner {
      open: Signal::new(Arc::default()),
      next: AtomicU64::new(1),
    }))
  }
}

impl Dialogs {
  /// Opens a dialog in place of the one that is open.
  pub fn open(&self, dialog: Dialog) {
    self.0.open.set(Arc::new([self.opened(dialog)]));
  }

  /// Opens a dialog over the one that is open. When it is closed, that one is there as it was.
  pub fn open_over(&self, dialog: Dialog) {
    let mut open = self.0.open.get_untracked().to_vec();
    if open.last().is_none_or(|last| last.dialog != dialog) {
      open.push(self.opened(dialog));
      self.0.open.set(open.into());
    }
  }

  fn opened(&self, dialog: Dialog) -> Opened {
    Opened {
      number: self.0.next.fetch_add(1, Ordering::Relaxed),
      dialog,
      open: Signal::new(true),
    }
  }

  pub fn close(&self, opened: &Opened) {
    let open = self.0.open.get_untracked();
    if open.contains(opened) {
      self
        .0
        .open
        .set(open.iter().filter(|open| *open != opened).cloned().collect());
    }
  }

  /// Closes what is open, whatever it is.
  pub fn close_all(&self) {
    set(&self.0.open, Arc::default());
  }

  /// All that are open, the topmost one last.
  pub fn all(&self) -> &Signal<Arc<[Opened]>> {
    &self.0.open
  }

  pub fn is_open(&self) -> bool {
    self.0.open.with_untracked(|open| !open.is_empty())
  }
}
