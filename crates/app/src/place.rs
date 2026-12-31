use std::collections::HashMap;
use std::mem;
use std::sync::Arc;

use lurq::core::{ElementRef, Signal};
use serde::{Deserialize, Serialize};
use simpleharness_link::changes::Lines;
use simpleharness_link::chat::{ChatId, Picture};
use simpleharness_link::import::Importable;
use simpleharness_link::project::Folder;
use simpleharness_link::storage::Target;
use simpleharness_link::told::Told;
use simpleharness_link::worktree::WorktreeId;
use simpleharness_ui::dialogs;
use simpleharness_ui::signals::{Truth, set};

use crate::known::Attached;
use crate::story::Turn;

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
  Usage,
  Servers,
  Devices,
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
  asks: Signal<u64>,
  message_box: Signal<u64>,
  entry: ElementRef,
  beginning: ElementRef,
  to_entry: Signal<u64>,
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
      asks: Signal::new(0),
      message_box: Signal::new(1),
      entry: ElementRef::new(),
      beginning: ElementRef::new(),
      to_entry: Signal::new(0),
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

  /// Another number after every `go`, also after one to where one is already, of which `now` says nothing.
  pub fn asks(&self) -> &Signal<u64> {
    &self.0.asks
  }

  /// The box takes the focus when it sees another number than the last one it knew, also one from before it was there.
  pub fn message_box(&self) -> &Signal<u64> {
    &self.0.message_box
  }

  pub fn to_message_box(&self) {
    self.0.message_box.update(|asked| *asked += 1);
  }

  pub fn entry_of_settings(&self) -> &ElementRef {
    &self.0.entry
  }

  pub fn beginning(&self) -> &ElementRef {
    &self.0.beginning
  }

  pub fn asks_for_entry(&self) -> &Signal<u64> {
    &self.0.to_entry
  }

  pub fn to_entry(&self) {
    self.0.to_entry.update(|asked| *asked += 1);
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
    self.0.asks.update(|asks| *asks += 1);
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
      self.to_entry();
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
  Changes {
    file: Option<String>,
  },
  Proposed {
    question: u64,
  },
  File {
    path: String,
  },
  Helpers {
    helper: Option<u32>,
  },
  Tasks {
    task: Option<u32>,
  },
  /// The runner remembers this, so it says nothing of the pages.
  Browser,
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
      Self::Browser => Some(Self::Browser),
      Self::File { .. } | Self::Proposed { .. } => None,
    }
  }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OpenPane {
  pub pane: Pane,
  pub pinned: bool,
}

#[derive(Clone)]
pub struct Led {
  pub into: Pane,
  pub back_to: ElementRef,
}

impl Led {
  pub fn is_from_details(&self) -> bool {
    !matches!(self.into, Pane::Proposed { .. })
  }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Proposal {
  pub question: u64,
  /// Of the whole change, not only of the file that is chosen.
  pub lines: Lines,
  /// A line is cut, and nobody has opened it yet.
  pub cut: bool,
}

pub struct Proposes {
  pub chat: u64,
  pub open: Vec<u64>,
  pub next: Option<u64>,
  pub decided: Option<u64>,
  pub turn: Option<Turn>,
  pub outlives_turn: bool,
}

/// The identity is another one once the window has let go of a chat and it comes back. A new chat has no number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChatHere {
  pub identity: u64,
  pub number: Option<ChatId>,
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
  asks: Signal<u64>,
  pinned: Signal<Arc<[OpenPane]>>,
  large: Signal<bool>,
  opened_by_itself: Signal<bool>,
  stand: Truth<Stand, OnScreen>,
  shown: Signal<Option<Proposal>>,
  proposed: Truth<Proposed, Option<Proposal>>,
  room: Signal<Room>,
  lines: ElementRef,
  led: Signal<Option<Led>>,
  way_in: ElementRef,
  has_room_beside: Signal<bool>,
}

#[derive(Default)]
struct Stand {
  chat_in_this_window: u64,
  own: Vec<OpenPane>,
  change: Change,
  is_large: bool,
  opened_by_itself: bool,
  of_chats: HashMap<u64, Vec<OpenPane>>,
  changes_of_chats: HashMap<ChatId, Change>,
  project: Option<String>,
  pinned_files: HashMap<String, OpenPane>,
}

#[derive(Default)]
struct Change {
  shown: Option<ShownChange>,
  turn: Option<u64>,
  put_away_in: Option<Option<u64>>,
}

#[derive(Clone, Copy)]
struct ShownChange {
  question: u64,
  opened_by_itself: bool,
  waits: bool,
}

#[derive(Default)]
struct Proposed {
  by: u64,
  shown: Option<Proposal>,
}

struct OnScreen {
  panes: Vec<OpenPane>,
  pinned: Vec<OpenPane>,
  is_large: bool,
  opened_by_itself: bool,
}

const PANES: usize = 2;

impl Default for Side {
  fn default() -> Self {
    let (panes, pinned, large) = (
      Signal::new(Arc::default()),
      Signal::new(Arc::default()),
      Signal::new(false),
    );
    let (opened_by_itself, led) = (Signal::new(false), Signal::new(None::<Led>));
    let show = {
      let (panes, pinned, large, led) = (panes.clone(), pinned.clone(), large.clone(), led.clone());
      let opened_by_itself = opened_by_itself.clone();
      move |on_screen: OnScreen| {
        let is_gone = |led: &Led| !on_screen.panes.iter().any(|open| open.pane.is_like(&led.into));
        let has_gone = led.with_untracked(|led| led.as_ref().is_some_and(is_gone));
        // Another thread can draw between the two, and would lay it over the page as one that the person has opened.
        if on_screen.opened_by_itself {
          set(&opened_by_itself, true);
        }
        set(&panes, on_screen.panes.into());
        set(&opened_by_itself, on_screen.opened_by_itself);
        set(&pinned, on_screen.pinned.into());
        set(&large, on_screen.is_large);
        if has_gone {
          led.set(None);
        }
      }
    };
    let shown = Signal::new(None);
    let show_proposed = {
      let shown = shown.clone();
      move |now| set(&shown, now)
    };
    Self(Arc::new(SideInner {
      sidebar: Signal::new(true),
      details: Signal::new(true),
      panes,
      asks: Signal::new(0),
      pinned,
      large,
      opened_by_itself,
      stand: Truth::new(Stand::default(), Stand::says, show),
      shown,
      proposed: Truth::new(Proposed::default(), |proposed| proposed.shown, show_proposed),
      room: Signal::new(Room::default()),
      lines: ElementRef::new(),
      led,
      way_in: ElementRef::new(),
      has_room_beside: Signal::new(true),
    }))
  }
}

impl Side {
  fn change<R>(&self, change: impl FnOnce(&mut Stand) -> R) -> R {
    self.0.stand.change(|stand| {
      let before = (stand.chat_in_this_window, !stand.panes().is_empty());
      let answer = change(stand);
      let goes_on = before == (stand.chat_in_this_window, true);
      stand.opened_by_itself = match goes_on {
        true => stand.opened_by_itself && !stand.panes().is_empty(),
        false => stand.has_only_what_opened_by_itself(),
      };
      answer
    })
  }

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

  /// Holds for the first pane. What takes its place leaves this as it is until the last one is closed, so that nothing moves.
  pub fn opened_by_itself(&self) -> &Signal<bool> {
    &self.0.opened_by_itself
  }

  pub fn enlarge(&self, is_large: bool) {
    self.change(|stand| stand.is_large = is_large);
  }

  pub fn lines(&self) -> &ElementRef {
    &self.0.lines
  }

  /// Is written only once the whole change is on the screen, for from then on it can be allowed.
  pub fn shown(&self) -> &Signal<Option<Proposal>> {
    &self.0.shown
  }

  pub fn proposes(&self) -> Proposing {
    let number = self.0.proposed.change(Proposed::next);
    Proposing {
      side: self.clone(),
      number,
    }
  }

  pub fn room(&self) -> &Signal<Room> {
    &self.0.room
  }

  pub fn open(&self, pane: Pane) {
    self.change(|stand| stand.open(pane));
    self.0.asks.update(|asks| *asks += 1);
  }

  pub(crate) fn has_room_beside(&self) -> &Signal<bool> {
    &self.0.has_room_beside
  }

  /// Without the person having asked for it, so it lies over nothing that they read or write. In a chat that is not shown it
  /// is there when they come.
  pub(crate) fn opens_by_itself(&self, chat: ChatHere, pane: Pane) {
    let has_room = self.0.has_room_beside.get_untracked();
    self.change(|stand| stand.opens_by_itself(chat, pane, has_room));
  }

  /// `from` may go while the pane is open, and come again.
  pub fn lead_into(&self, pane: Pane, from: &ElementRef) {
    self.open(pane.clone());
    self.0.led.set(Some(Led {
      into: pane,
      back_to: from.clone(),
    }));
  }

  pub fn led(&self) -> &Signal<Option<Led>> {
    &self.0.led
  }

  pub fn way_in(&self) -> &ElementRef {
    &self.0.way_in
  }

  /// Another number after every `open`, also after one of what is open already, of which `panes` says nothing.
  pub fn asks(&self) -> &Signal<u64> {
    &self.0.asks
  }

  pub fn close(&self, pane: &Pane) {
    self.change(|stand| match pane {
      Pane::Proposed { .. } => stand.change.is_put_away(),
      _ => stand.own.retain(|open| !open.pane.is_like(pane)),
    });
  }

  /// Not a proposed change: that goes with its question.
  pub fn pin(&self, pane: &Pane, pinned: bool) {
    self.change(|stand| {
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

  /// By the window's own numbers, for a new chat has none of the runner. A new chat can also go into another project.
  pub(crate) fn turn(&self, from: ChatHere, to: ChatHere, project: Option<String>) {
    self.change(|stand| {
      stand.chat_in_this_window = to.identity;
      if from.identity != to.identity || stand.project != project {
        stand.turn(from, to, project);
      }
    });
    if from.identity != to.identity && self.0.led.with_untracked(Option::is_some) {
      self.0.led.set(None);
    }
  }

  pub(crate) fn follows(&self, proposes: &Proposes) {
    let (has_opened, is_decided) = self.change(|stand| {
      let has_opened = stand.follows(proposes);
      (has_opened, stand.change.shown.is_some_and(|shown| !shown.waits))
    });
    if has_opened {
      self.0.asks.update(|asks| *asks += 1);
    }
    // The approval that has led into it is gone, and with it the way back.
    let is_led = |led: &Option<Led>| led.as_ref().is_some_and(|led| !led.is_from_details());
    if is_decided && self.0.led.with_untracked(is_led) {
      self.0.led.set(None);
    }
  }

  pub fn pinned(&self) -> Vec<OpenPane> {
    self.0.pinned.get().to_vec()
  }

  pub fn put(&self, panes: Vec<OpenPane>) {
    self.change(|stand| {
      stand.own = panes;
      stand.change.shown = None;
    });
  }
}

impl Proposed {
  fn next(&mut self) -> u64 {
    self.by += 1;
    self.shown = None;
    self.by
  }
}

/// Of the panes for proposed changes only the last one is heard. While one goes, another thread can still be about to say what
/// it shows.
pub struct Proposing {
  side: Side,
  number: u64,
}

impl Proposing {
  pub fn shows(&self, now: Option<Proposal>) {
    self.if_heard(|proposed| proposed.shown = now);
  }

  pub fn ends(&self) {
    self.if_heard(|proposed| {
      proposed.next();
    });
  }

  fn if_heard(&self, change: impl FnOnce(&mut Proposed)) {
    self.side.0.proposed.change(|proposed| {
      if proposed.by == self.number {
        change(proposed);
      }
    });
  }
}

impl Stand {
  fn open(&mut self, pane: Pane) {
    // It may have been said while there was none.
    self.is_large &= !self.panes().is_empty();
    if let Pane::Proposed { question } = pane {
      self.change.is_asked_for(question);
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
      self.change.is_put_away();
    }
  }

  fn follows(&mut self, proposes: &Proposes) -> bool {
    if proposes.chat != self.chat_in_this_window {
      return false;
    }
    let (had_panes, had_change) = (!self.panes().is_empty(), self.change.shown.is_some());
    self.change.follows(proposes);
    let has_opened = !had_change && self.change.shown.is_some();
    if has_opened {
      // It may have been said while there was none.
      self.is_large &= had_panes;
    }
    has_opened
  }

  fn opens_by_itself(&mut self, chat: ChatHere, pane: Pane, has_room: bool) {
    let is_shown = chat.identity == self.chat_in_this_window;
    if is_shown && (!has_room || self.is_large) {
      return;
    }
    let (own, change) = match is_shown {
      true => (&mut self.own, Some(&mut self.change)),
      false => (
        self.of_chats.entry(chat.identity).or_default(),
        chat.number.and_then(|number| self.changes_of_chats.get_mut(&number)),
      ),
    };
    if let Some(change) = change {
      // Nobody has to decide about that one any more.
      change.shown = change.shown.filter(|shown| shown.waits);
    }
    if own.iter().any(|open| open.pane.is_like(&pane)) {
      return;
    }
    own.retain(|open| open.pinned);
    own.truncate(PANES - 1);
    own.push(OpenPane { pane, pinned: false });
  }

  fn panes(&self) -> Vec<OpenPane> {
    let Some(ShownChange { question, .. }) = self.change.shown else {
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

  fn has_only_what_opened_by_itself(&self) -> bool {
    self.own.is_empty() && self.change.shown.is_some_and(|shown| shown.opened_by_itself)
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
      opened_by_itself: self.opened_by_itself,
      panes,
    }
  }

  fn turn(&mut self, from: ChatHere, to: ChatHere, project: Option<String>) {
    let left = mem::replace(&mut self.project, project);
    let is_same_project = left == self.project;
    let (pinned, own) = mem::take(&mut self.own).into_iter().partition(|open| open.pinned);
    self.of_chats.insert(from.identity, own);
    let mut now: Vec<OpenPane> = Vec::new();
    for open in pinned {
      match (open.pane.elsewhere(), &left) {
        (Some(pane), _) => now.push(OpenPane { pane, pinned: true }),
        (None, _) if is_same_project => now.push(open),
        (None, Some(left)) => drop(self.pinned_files.insert(left.clone(), open)),
        (None, None) => {}
      }
    }
    let has_place =
      |now: &[OpenPane], open: &OpenPane| now.len() < PANES && !now.iter().any(|other| other.pane.is_like(&open.pane));
    if let Some(project) = &self.project
      && let Some(file) = self.pinned_files.remove(project)
    {
      match has_place(&now, &file) {
        true => now.push(file),
        false => drop(self.pinned_files.insert(project.clone(), file)),
      }
    }
    for open in self.of_chats.remove(&to.identity).unwrap_or_default() {
      if has_place(&now, &open) {
        now.push(open);
      }
    }
    self.own = now;
    let left = mem::take(&mut self.change);
    if let Some(from) = from.number {
      self.changes_of_chats.insert(from, left);
    }
    let own = to.number.and_then(|to| self.changes_of_chats.remove(&to));
    self.change = own.unwrap_or_default();
    self.is_large = false;
  }
}

impl Change {
  fn is_put_away(&mut self) {
    if self.shown.take().is_some() {
      self.put_away_in = Some(self.turn);
    }
  }

  fn is_asked_for(&mut self, question: u64) {
    let before = self.shown.filter(|shown| shown.question == question);
    self.shown = Some(before.unwrap_or(ShownChange {
      question,
      opened_by_itself: false,
      waits: true,
    }));
    self.put_away_in = None;
  }

  fn follows(&mut self, proposes: &Proposes) {
    self.turn = proposes.turn.map(|turn| turn.number);
    let is_unwanted = self.put_away_in == Some(self.turn);
    self.shown = self.shown.and_then(|shown| shown.goes_on(proposes));
    if let Some(question) = proposes.next.filter(|_| !is_unwanted) {
      self.shown = Some(ShownChange {
        question,
        opened_by_itself: self.shown.is_none_or(|shown| shown.opened_by_itself),
        waits: true,
      });
    }
  }
}

impl ShownChange {
  fn goes_on(self, proposes: &Proposes) -> Option<Self> {
    if proposes.open.contains(&self.question) {
      return Some(self);
    }
    // It can also have been a later one, answered in another window. Code of a command is never among them.
    let question = proposes.decided.filter(|decided| *decided >= self.question)?;
    // They are numbers of entries, so one from an earlier turn is lower than the beginning of this one.
    let is_of_this_turn = |turn: Turn| !turn.is_over && question > turn.number;
    let has_a_reason = proposes.outlives_turn || proposes.turn.is_some_and(is_of_this_turn);
    let stays = !self.opened_by_itself || has_a_reason || proposes.next.is_some();
    stays.then_some(Self {
      question,
      waits: false,
      ..self
    })
  }
}

pub type Dialogs = dialogs::Dialogs<Dialog>;
pub type Opened = dialogs::Opened<Dialog>;

#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
  Install {
    agent: simpleharness_link::settings::AgentKind,
    update: bool,
  },
  Folder {
    folder: Folder,
    /// Without one the folder becomes a project itself.
    trusted_by: Option<String>,
    takes_draft: bool,
  },
  RemoveProject {
    project: String,
  },
  Search,
  DeleteChat {
    chat: ChatId,
  },
  ReleaseFile {
    file: u64,
  },
  RemoveWorktree {
    worktree: WorktreeId,
    chat: ChatId,
  },
  GoBack {
    chat: ChatId,
    before: u64,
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
  ImportServers {
    found: Arc<Importable>,
  },
  Secret(SecretIs),
  RemoveSecret {
    secret: String,
  },
  Closing,
  Update,
  UpdateWaits {
    version: String,
  },
  WhatChanged,
  MoveData {
    target: Target,
  },
  MoveDataWaits {
    to: String,
  },
  MovingData,
  DataNotMoved {
    why: Told,
  },
  ConnectToRelay {
    /// Of this computer, as long as the person has given it no other.
    name: String,
  },
  AddDevice,
  NamePhone {
    device: String,
    name: String,
    /// It has just come in, and is not named anew.
    is_new: bool,
  },
  RemoveDevice {
    device: String,
    name: String,
  },
  DisconnectRelay {
    relay: String,
    /// Of this computer.
    name: String,
  },
}

#[derive(Clone, Debug, PartialEq)]
pub enum SecretIs {
  /// `None` for every project.
  New {
    project: Option<String>,
  },
  Kept {
    secret: String,
  },
  /// By a command in JavaScript that waits for it.
  Wanted {
    chat: ChatId,
    question: u64,
    command: String,
    project: String,
    name: String,
    purpose: String,
  },
}

impl SecretIs {
  pub fn project(&self) -> Option<&str> {
    match self {
      Self::New { project } => project.as_deref(),
      Self::Kept { .. } => None,
      Self::Wanted { project, .. } => Some(project),
    }
  }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Seen {
  Local { picture: Attached, folder: String },
  Kept { chat: ChatId, picture: Picture },
  Attached(Attached),
}
