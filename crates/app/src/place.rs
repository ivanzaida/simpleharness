//! Where the person is: which page they see, what stands beside it, and what lies over it.

use std::collections::HashMap;
use std::mem;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lurq::core::{ElementRef, Signal};
use serde::{Deserialize, Serialize};
use simpleharness_link::chat::{ChatId, Picture};
use simpleharness_link::project::Folder;
use simpleharness_link::turn::Image;

use crate::signals::{Truth, set};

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
  trail: Truth<Trail, (Place, Leads)>,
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

/// What is shown, what was shown before, the last one last, and what one came back from, the next one last.
struct Trail {
  now: Place,
  back: Vec<Place>,
  forward: Vec<Place>,
}

/// So many places are kept to go back to.
const TRAIL: usize = 100;

impl Places {
  pub fn new(at: Place) -> Self {
    let (now, leads) = (Signal::new(at.clone()), Signal::new(Leads::default()));
    let trail = Trail {
      now: at,
      back: Vec::new(),
      forward: Vec::new(),
    };
    let show = {
      let (now, leads) = (now.clone(), leads.clone());
      move |(place, leading)| {
        set(&now, place);
        set(&leads, leading);
      }
    };
    Self(Arc::new(PlacesInner {
      now,
      leads,
      trail: Truth::new(trail, |trail| (trail.now.clone(), trail.leads()), show),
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
    let writes = !matches!(to, Place::Settings(_));
    self.0.trail.change(|trail| trail.go(to));
    if writes {
      self.to_message_box();
    }
  }

  pub fn back(&self) {
    let step = |Trail { now, back, forward }: &mut Trail| step(now, back, forward);
    self.0.trail.change(step);
  }

  pub fn forward(&self) {
    let step = |Trail { now, back, forward }: &mut Trail| step(now, forward, back);
    self.0.trail.change(step);
  }

  /// Takes places that are gone out of back and forward. If the page that is shown is one of them, the person is where they
  /// were before it, else in a new chat.
  pub fn forget(&self, gone: impl Fn(&Place) -> bool) {
    let is_elsewhere = self.0.trail.change(|trail| trail.forget(&gone));
    let renaming = self.0.renaming.get_untracked();
    if renaming.is_some_and(|renaming| gone(&Place::Chat(renaming.chat))) {
      self.0.renaming.set(None);
    }
    if is_elsewhere {
      self.to_message_box();
    }
  }

  /// A page has become another one, and going back leads to that: a new chat that has begun, or one that could not begin. Of
  /// new chats only the last one is meant, for each was one of its own.
  pub fn becomes(&self, from: &Place, to: &Place) {
    self.0.trail.change(|trail| trail.becomes(from, to));
  }
}

impl Trail {
  fn leads(&self) -> Leads {
    Leads {
      back: !self.back.is_empty(),
      forward: !self.forward.is_empty(),
    }
  }

  fn go(&mut self, to: Place) {
    if self.now == to {
      return;
    }
    self.forward.clear();
    self.back.push(mem::replace(&mut self.now, to));
    let many = self.back.len();
    self.back.drain(..many.saturating_sub(TRAIL));
  }

  /// Says whether another page is shown now.
  fn forget(&mut self, gone: impl Fn(&Place) -> bool) -> bool {
    let Self { now, back, forward } = self;
    for side in [&mut *back, &mut *forward] {
      side.retain(|place| !gone(place));
      side.dedup();
    }
    let is_gone = gone(now);
    if is_gone {
      *now = back.pop().unwrap_or(Place::NewChat { project: None });
    }
    // What stood on both sides of a place that is gone is one page now.
    for side in [back, forward] {
      while side.last() == Some(now) {
        side.pop();
      }
    }
    is_gone
  }

  fn becomes(&mut self, from: &Place, to: &Place) {
    let Self { now, back, forward } = self;
    let is_shown = now == from;
    let same = back.iter_mut().rev().chain(forward.iter_mut().rev());
    let many = match from {
      Place::Chat(_) => usize::MAX,
      _ => usize::from(!is_shown),
    };
    for place in same.filter(|place| *place == from).take(many) {
      *place = to.clone();
    }
    if is_shown {
      *now = to.clone();
    }
  }
}

/// Shows the last place of one side, and puts the one that was shown on the other.
fn step(now: &mut Place, from: &mut Vec<Place>, to: &mut Vec<Place>) {
  if let Some(next) = from.pop() {
    to.push(mem::replace(now, next));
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
  pinned: Signal<Arc<[OpenPane]>>,
  large: Signal<bool>,
  stand: Truth<Stand, OnScreen>,
  shown: Signal<Option<Proposal>>,
  room: Signal<Room>,
  lines: ElementRef,
}

/// Which panes there are, also those that are not on the screen.
#[derive(Default)]
struct Stand {
  /// What the person has opened in this chat, from top to bottom.
  own: Vec<OpenPane>,
  /// The question whose change stands in place of these.
  proposed: Option<u64>,
  is_large: bool,
  /// What was open in the other chats when the person left them.
  of_chats: HashMap<u64, Vec<OpenPane>>,
}

/// What the signals have of it.
struct OnScreen {
  panes: Vec<OpenPane>,
  pinned: Vec<OpenPane>,
  is_large: bool,
}

/// So many panes at once: more would leave none of them room.
const PANES: usize = 2;

impl Default for Side {
  fn default() -> Self {
    let (panes, pinned, large) = (
      Signal::new(Arc::default()),
      Signal::new(Arc::default()),
      Signal::new(false),
    );
    let show = {
      let (panes, pinned, large) = (panes.clone(), pinned.clone(), large.clone());
      move |on_screen: OnScreen| {
        set(&panes, on_screen.panes.into());
        set(&pinned, on_screen.pinned.into());
        set(&large, on_screen.is_large);
      }
    };
    Self(Arc::new(SideInner {
      sidebar: Signal::new(true),
      details: Signal::new(true),
      panes,
      pinned,
      large,
      stand: Truth::new(Stand::default(), Stand::says, show),
      shown: Signal::new(None),
      room: Signal::new(Room::default()),
      lines: ElementRef::new(),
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

  /// Whether the panes are as large as the window allows: `frame.rs` then lets them lie over the lines of the chat, and puts
  /// the sidebar away. `enlarge` writes it, and the end of the last pane or another chat takes it back.
  pub fn large(&self) -> &Signal<bool> {
    &self.0.large
  }

  pub fn enlarge(&self, is_large: bool) {
    self.0.stand.change(|stand| stand.is_large = is_large);
  }

  /// The element with the lines of the chat that is shown. A pane that lies over the chat covers this one and nothing else:
  /// what an agent asks and the message box stand below it. `chat.rs` puts it there.
  pub fn lines(&self) -> &ElementRef {
    &self.0.lines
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
    self.0.stand.change(|stand| stand.open(pane));
  }

  /// Closes a pane, whatever is chosen in it. After a proposed change what was open before it comes back.
  pub fn close(&self, pane: &Pane) {
    self.0.stand.change(|stand| match pane {
      Pane::Proposed { .. } => stand.proposed = None,
      _ => stand.own.retain(|open| !open.pane.is_like(pane)),
    });
  }

  /// Pins a pane, or lets it go again. A proposed change goes with its question and cannot be pinned.
  pub fn pin(&self, pane: &Pane, pinned: bool) {
    self.0.stand.change(|stand| {
      for open in stand.own.iter_mut().filter(|open| open.pane.is_like(pane)) {
        open.pinned = pinned;
      }
    });
  }

  /// Whether a pane like this is open, whatever is chosen in it: for the button that opens it. Reads a signal.
  pub fn is_open(&self, pane: &Pane) -> bool {
    self
      .0
      .panes
      .with(|panes| panes.iter().any(|open| open.pane.is_like(pane)))
  }

  /// Whether this very pane is open, with the same chosen in it: for the step that opens it. Reads a signal.
  pub fn shows(&self, pane: &Pane) -> bool {
    self.0.panes.with(|panes| panes.iter().any(|open| open.pane == *pane))
  }

  /// The person has gone from one chat to another, by the numbers the window has for them. Each has its own panes. The
  /// pinned ones are there in every chat.
  pub(crate) fn turn(&self, from: u64, to: u64) {
    self.0.stand.change(|stand| stand.turn(from, to));
  }

  /// Takes a proposed change away whose question is no longer open.
  pub(crate) fn asked(&self, is_open: impl Fn(u64) -> bool) {
    self.0.stand.change(|stand| {
      stand.proposed = stand.proposed.filter(|question| is_open(*question));
    });
  }

  /// The pinned ones, for the next start of the window. Reads a signal.
  pub fn pinned(&self) -> Vec<OpenPane> {
    self.0.pinned.get().to_vec()
  }

  /// Opens these and no others, as after a start.
  pub fn put(&self, panes: Vec<OpenPane>) {
    self.0.stand.change(|stand| {
      stand.own = panes;
      stand.proposed = None;
    });
  }
}

impl Stand {
  fn open(&mut self, pane: Pane) {
    // With the last pane its size was over.
    self.is_large &= !self.panes().is_empty();
    if let Pane::Proposed { question } = pane {
      self.proposed = Some(question);
      return;
    }
    if let Some(same) = self.own.iter_mut().find(|open| open.pane.is_like(&pane)) {
      same.pane = pane.clone();
    } else {
      self.own.retain(|open| open.pinned);
      self.own.truncate(PANES - 1);
      self.own.push(OpenPane {
        pane: pane.clone(),
        pinned: false,
      });
    }
    // If it needs the place of the proposed change, that one goes.
    if !self.panes().iter().any(|open| open.pane == pane) {
      self.proposed = None;
    }
  }

  fn panes(&self) -> Vec<OpenPane> {
    let Some(question) = self.proposed else {
      return self.own.clone();
    };
    let pinned = self.own.iter().filter(|open| open.pinned);
    let mut panes: Vec<OpenPane> = pinned.take(PANES - 1).cloned().collect();
    panes.push(OpenPane {
      pane: Pane::Proposed { question },
      pinned: false,
    });
    panes
  }

  /// The pinned ones as they are in every chat.
  fn everywhere(&self) -> Vec<OpenPane> {
    let pinned = self.own.iter().filter(|open| open.pinned);
    let everywhere = pinned.filter_map(|open| open.pane.elsewhere());
    everywhere.map(|pane| OpenPane { pane, pinned: true }).collect()
  }

  fn says(&self) -> OnScreen {
    let panes = self.panes();
    OnScreen {
      pinned: self.everywhere(),
      is_large: self.is_large && !panes.is_empty(),
      panes,
    }
  }

  fn turn(&mut self, from: u64, to: u64) {
    let mut now = self.everywhere();
    let mut own = mem::take(&mut self.own);
    own.retain(|open| !open.pinned || open.pane.elsewhere().is_none());
    self.of_chats.insert(from, own);
    for open in self.of_chats.remove(&to).unwrap_or_default() {
      if now.len() < PANES && !now.iter().any(|other| other.pane.is_like(&open.pane)) {
        now.push(open);
      }
    }
    self.own = now;
    self.proposed = None;
    self.is_large = false;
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
  enter: Arc<Mutex<Option<Enter>>>,
}

type Enter = Arc<dyn Fn() + Send + Sync>;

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

  /// Says what Enter does in it, which is what its main button does. It is said in `render`, each time anew. The key is
  /// for whoever has the focus first: a button, a menu, a field of several lines.
  pub fn on_enter(&self, does: impl Fn() + Send + Sync + 'static) {
    *self.lock() = Some(Arc::new(does));
  }

  /// Whether it does something.
  pub(crate) fn enter(&self) -> bool {
    let does = self.lock().clone();
    does.map(|does| does()).is_some()
  }

  fn lock(&self) -> MutexGuard<'_, Option<Enter>> {
    self.enter.lock().unwrap_or_else(PoisonError::into_inner)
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
  all: Signal<Arc<[Opened]>>,
  open: Truth<Vec<Opened>, Arc<[Opened]>>,
  next: AtomicU64,
}

impl Default for Dialogs {
  fn default() -> Self {
    let all = Signal::new(Arc::default());
    let show = {
      let all = all.clone();
      move |open| set(&all, open)
    };
    Self(Arc::new(DialogsInner {
      all,
      open: Truth::new(Vec::new(), |open: &Vec<Opened>| open.as_slice().into(), show),
      next: AtomicU64::new(1),
    }))
  }
}

impl Dialogs {
  /// Opens a dialog in place of the one that is open.
  pub fn open(&self, dialog: Dialog) {
    let opened = self.opened(dialog);
    self.0.open.change(|open| *open = vec![opened]);
  }

  /// Opens a dialog over the one that is open. When it is closed, that one is there as it was.
  pub fn open_over(&self, dialog: Dialog) {
    let opened = self.opened(dialog);
    self.0.open.change(|open| {
      if open.last().is_none_or(|last| last.dialog != opened.dialog) {
        open.push(opened);
      }
    });
  }

  fn opened(&self, dialog: Dialog) -> Opened {
    Opened {
      number: self.0.next.fetch_add(1, Ordering::Relaxed),
      dialog,
      open: Signal::new(true),
      enter: Arc::default(),
    }
  }

  pub fn close(&self, opened: &Opened) {
    self.0.open.change(|open| open.retain(|open| open != opened));
  }

  /// Closes what is open, whatever it is.
  pub fn close_all(&self) {
    self.0.open.change(Vec::clear);
  }

  /// All that are open, the topmost one last.
  pub fn all(&self) -> &Signal<Arc<[Opened]>> {
    &self.0.all
  }

  pub fn is_open(&self) -> bool {
    self.topmost().is_some()
  }

  pub(crate) fn topmost(&self) -> Option<Opened> {
    self.0.all.with_untracked(|open| open.last().cloned())
  }
}
