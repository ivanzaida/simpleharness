use std::collections::HashMap;
use std::mem;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lurq::app::ctx::Ctx;
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use serde::{Deserialize, Serialize};
use simpleharness_link::changes::Lines;
use simpleharness_link::chat::{ChatId, Picture};
use simpleharness_link::project::Folder;
use simpleharness_link::turn::Image;
use simpleharness_ui::signals::{Truth, set};


#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Place {
  /// Without a project the first one is meant.
  NewChat {
    project: Option<String>,
  },
  Chat(ChatId),
  Settings(Page),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Page {
  General,
  Agents,
  Servers,
  /// By its folder.
  Project(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Renaming {
  pub chat: ChatId,
  pub at: NamedAt,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NamedAt {
  TitleBar,
  Sidebar,
}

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

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Leads {
  pub back: bool,
  pub forward: bool,
}

struct Trail {
  now: Place,
  back: Vec<Place>,
  forward: Vec<Place>,
}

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

  /// The box takes the focus when it sees another number than the last one it knew, also one from before it was there.
  pub fn message_box(&self) -> &Signal<u64> {
    &self.0.message_box
  }

  pub fn to_message_box(&self) {
    self.0.message_box.update(|asked| *asked += 1);
  }

  pub fn renaming(&self) -> &Signal<Option<Renaming>> {
    &self.0.renaming
  }

  pub fn in_front(&self) -> &Signal<bool> {
    &self.0.in_front
  }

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

  /// Of new chats only the last one is meant, for each was one of its own.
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

fn step(now: &mut Place, from: &mut Vec<Place>, to: &mut Vec<Place>) {
  if let Some(next) = from.pop() {
    to.push(mem::replace(now, next));
  }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pane {
  Changes { file: Option<String> },
  Proposed { question: u64 },
  File { path: String },
  Helpers { helper: Option<u32> },
  Tasks { task: Option<u32> },
}

impl Pane {
  pub fn is_like(&self, other: &Self) -> bool {
    std::mem::discriminant(self) == std::mem::discriminant(other)
  }

  fn elsewhere(&self) -> Option<Self> {
    match self {
      Self::Changes { .. } => Some(Self::Changes { file: None }),
      Self::Helpers { .. } => Some(Self::Helpers { helper: None }),
      Self::Tasks { .. } => Some(Self::Tasks { task: None }),
      Self::File { .. } | Self::Proposed { .. } => None,
    }
  }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OpenPane {
  pub pane: Pane,
  pub pinned: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Proposal {
  pub question: u64,
  /// Of the whole change, not only of the file that is chosen.
  pub lines: Lines,
  /// A line is cut, and nobody has opened it yet.
  pub cut: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
  pub sidebar: bool,
  pub details: bool,
  /// Else it lies over the chat.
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

#[derive(Default)]
struct Stand {
  own: Vec<OpenPane>,
  proposed: Option<u64>,
  is_large: bool,
  of_chats: HashMap<u64, Vec<OpenPane>>,
}

struct OnScreen {
  panes: Vec<OpenPane>,
  pinned: Vec<OpenPane>,
  is_large: bool,
}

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
  /// What the person wants, as for the details. Whether it fits says `room`.
  pub fn sidebar(&self) -> &Signal<bool> {
    &self.0.sidebar
  }

  pub fn details(&self) -> &Signal<bool> {
    &self.0.details
  }

  pub fn panes(&self) -> &Signal<Arc<[OpenPane]>> {
    &self.0.panes
  }

  pub fn large(&self) -> &Signal<bool> {
    &self.0.large
  }

  pub fn enlarge(&self, is_large: bool) {
    self.0.stand.change(|stand| stand.is_large = is_large);
  }

  pub fn lines(&self) -> &ElementRef {
    &self.0.lines
  }

  /// Is written only once the whole change is on the screen, for from then on it can be allowed.
  pub fn shown(&self) -> &Signal<Option<Proposal>> {
    &self.0.shown
  }

  pub fn room(&self) -> &Signal<Room> {
    &self.0.room
  }

  pub fn open(&self, pane: Pane) {
    self.0.stand.change(|stand| stand.open(pane));
  }

  pub fn close(&self, pane: &Pane) {
    self.0.stand.change(|stand| match pane {
      Pane::Proposed { .. } => stand.proposed = None,
      _ => stand.own.retain(|open| !open.pane.is_like(pane)),
    });
  }

  /// Not a proposed change: that goes with its question.
  pub fn pin(&self, pane: &Pane, pinned: bool) {
    self.0.stand.change(|stand| {
      for open in stand.own.iter_mut().filter(|open| open.pane.is_like(pane)) {
        open.pinned = pinned;
      }
    });
  }

  /// Whatever is chosen in it. `shows` is for this very one.
  pub fn is_open(&self, pane: &Pane) -> bool {
    self
      .0
      .panes
      .with(|panes| panes.iter().any(|open| open.pane.is_like(pane)))
  }

  pub fn shows(&self, pane: &Pane) -> bool {
    self.0.panes.with(|panes| panes.iter().any(|open| open.pane == *pane))
  }

  /// By the window's own numbers, for a new chat has none of the runner.
  pub(crate) fn turn(&self, from: u64, to: u64) {
    self.0.stand.change(|stand| stand.turn(from, to));
  }

  pub(crate) fn asked(&self, is_open: impl Fn(u64) -> bool) {
    self.0.stand.change(|stand| {
      stand.proposed = stand.proposed.filter(|question| is_open(*question));
    });
  }

  pub fn pinned(&self) -> Vec<OpenPane> {
    self.0.pinned.get().to_vec()
  }

  pub fn put(&self, panes: Vec<OpenPane>) {
    self.0.stand.change(|stand| {
      stand.own = panes;
      stand.proposed = None;
    });
  }
}

impl Stand {
  fn open(&mut self, pane: Pane) {
    // It may have been said while there was none.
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

#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
  Folder {
    folder: Folder,
    /// Without one the folder becomes a project itself.
    trusted_by: Option<String>,
  },
  RemoveProject {
    project: String,
  },
  Search,
  DeleteChat {
    chat: ChatId,
  },
  Picture {
    pictures: Arc<[Seen]>,
    at: usize,
  },
  RemoveAccount {
    account: String,
  },
  AddAccount {
    agent: Option<String>,
  },
  Key {
    account: String,
  },
  /// It makes the first account. The key of one that is there is `Key`.
  DeepSeekKey,
  AddApi,
  EditApi {
    name: String,
  },
  RemoveServer {
    server: String,
  },
  Server {
    server: Option<String>,
  },
  Closing,
  /// Only tests open one: they need a dialog that no screen changes.
  Own(Own),
}

#[derive(Clone, Copy, Debug)]
pub struct Own {
  pub name: &'static str,
  pub draws: fn(&mut Ctx, Opened) -> Element,
}

impl PartialEq for Own {
  fn eq(&self, other: &Self) -> bool {
    self.name == other.name
  }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Seen {
  Kept { chat: ChatId, picture: Picture },
  Attached(Image),
}

#[derive(Clone)]
pub struct Opened {
  number: u64,
  dialog: Dialog,
  open: Signal<bool>,
  enter: Arc<Mutex<Enter>>,
}

#[derive(Default)]
struct Enter {
  does: Option<Arc<dyn Fn() + Send + Sync>>,
  is_closed: bool,
}

impl Opened {
  pub fn number(&self) -> u64 {
    self.number
  }

  pub fn dialog(&self) -> &Dialog {
    &self.dialog
  }

  pub fn open(&self) -> &Signal<bool> {
    &self.open
  }

  /// Say it anew in each `render`, or Enter goes on with what an earlier one knew. A button, a menu or a field that has the
  /// focus gets the key first.
  pub fn on_enter(&self, does: impl Fn() + Send + Sync + 'static) {
    let mut enter = self.lock();
    // A last `render` can come after the dialog is closed.
    if !enter.is_closed {
      enter.does = Some(Arc::new(does));
    }
  }

  pub(crate) fn enter(&self) -> bool {
    let does = self.lock().does.clone();
    does.map(|does| does()).is_some()
  }

  /// What Enter does holds the dialog itself, and often a key that was typed. Nobody would ever free them.
  fn end(&self) {
    let does = {
      let mut enter = self.lock();
      enter.is_closed = true;
      enter.does.take()
    };
    drop(does);
  }

  fn lock(&self) -> MutexGuard<'_, Enter> {
    self.enter.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

impl PartialEq for Opened {
  fn eq(&self, other: &Self) -> bool {
    self.number == other.number
  }
}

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
  pub fn open(&self, dialog: Dialog) {
    let opened = self.opened(dialog);
    let gone = self.0.open.change(|open| mem::replace(open, vec![opened]));
    gone.iter().for_each(Opened::end);
  }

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
    opened.end();
  }

  pub fn close_all(&self) {
    let gone = self.0.open.change(mem::take);
    gone.iter().for_each(Opened::end);
  }

  /// The topmost one last.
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
