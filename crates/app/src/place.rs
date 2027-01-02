use std::collections::{BTreeMap, HashMap};
use std::mem;
use std::sync::{Arc, OnceLock};

use lurq::core::{Effect, ElementRef, Signal};
use serde::{Deserialize, Serialize};
use simpleharness_link::changes::Lines;
use simpleharness_link::chat::{ChatId, Picture};
use simpleharness_link::import::Importable;
use simpleharness_link::project::Folder;
use simpleharness_link::storage::Target;
use simpleharness_link::told::Told;
use simpleharness_link::worktree::WorktreeId;
use simpleharness_ui::dialogs;
use simpleharness_ui::kept::Kept;
use simpleharness_ui::signals::{Truth, set};

use crate::known::Attached;
use crate::side::tasks::shown::Choice;
use crate::story::Turn;
use crate::way::{Computer, Way};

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
  Worktrees,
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
  /// That of this computer, if it is another one.
  here: Option<Places>,
  of: Computer,
  way: Way,
  now: Signal<Place>,
  asks: Signal<u64>,
  message_box: Signal<u64>,
  entry: ElementRef,
  beginning: ElementRef,
  to_entry: Signal<u64>,
  renaming: Signal<Option<Renaming>>,
  in_front: Signal<bool>,
  seen: Signal<bool>,
  _follows: [Option<Effect>; 2],
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Leads {
  pub back: bool,
  pub forward: bool,
}

impl Places {
  pub fn new(at: Place) -> Self {
    Self::on(&Way::new(at), Computer::THIS, None)
  }

  pub fn beside(&self, of: Computer) -> Self {
    Self::on(self.way(), of, Some(self.clone()))
  }

  fn on(way: &Way, of: Computer, here: Option<Self>) -> Self {
    let in_front = Signal::new(false);
    let follows = {
      let (way, in_front) = (way.clone(), in_front.clone());
      Effect::new(move || {
        let (front, is_window_in_front) = (way.front().get(), way.is_window_in_front().get());
        set(&in_front, is_window_in_front && front == of);
      })
    };
    let (seen, sees) = match here {
      None => (in_front.clone(), None),
      Some(_) => {
        let (way, seen) = (way.clone(), Signal::new(false));
        let shown = seen.clone();
        let sees = Effect::new(move || {
          let (stop, is_window_in_front) = (way.stop().get(), way.is_window_in_front().get());
          let has_its_part = matches!(&stop.place, Place::Settings(page) if !matches!(page, Page::Project(_)));
          set(&shown, is_window_in_front && (stop.at == of || has_its_part));
        });
        (seen, Some(sees))
      }
    };
    Self(Arc::new(PlacesInner {
      of,
      way: way.clone(),
      now: way.place_of(of),
      asks: Signal::new(0),
      message_box: Signal::new(1),
      entry: here
        .as_ref()
        .map_or_else(ElementRef::new, |here| here.entry_of_settings().clone()),
      beginning: ElementRef::new(),
      to_entry: Signal::new(0),
      renaming: Signal::new(None),
      in_front,
      seen,
      _follows: [Some(follows), sees],
      here,
    }))
  }

  pub fn way(&self) -> &Way {
    &self.0.way
  }

  pub fn now(&self) -> &Signal<Place> {
    &self.0.now
  }

  pub fn leads(&self) -> &Signal<Leads> {
    self.0.way.leads()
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

  /// Whether the window shows a page of this computer, also while the window itself is behind others.
  pub fn are_shown(&self) -> bool {
    self.0.way.front().get_untracked() == self.0.of
  }

  /// Also while the settings are in front, which have a part for each computer.
  pub fn is_seen(&self) -> &Signal<bool> {
    &self.0.seen
  }

  pub fn go(&self, to: Place) {
    // But for a project there is one page for all computers.
    if let (Some(here), Place::Settings(page)) = (&self.0.here, &to)
      && !matches!(page, Page::Project(_))
    {
      return here.go(to);
    }
    let writes = !matches!(to, Place::Settings(_));
    self.0.way.go(self.0.of, to);
    self.0.asks.update(|asks| *asks += 1);
    if writes {
      self.to_message_box();
    }
  }

  pub fn back(&self) {
    self.0.way.back();
  }

  pub fn forward(&self) {
    self.0.way.forward();
  }

  pub fn forget(&self, gone: impl Fn(&Place) -> bool) {
    let is_elsewhere = self.0.way.forget(self.0.of, &gone);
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
    self.0.way.becomes(self.0.of, from, to);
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
    /// Of this task, for the next runner gives its number to another one. An older version has not kept it.
    #[serde(default)]
    begun: Option<u64>,
  },
  /// Of all pages, each of which has a tab. The runner remembers this, so it says nothing of them.
  Browser,
  Terminal,
}

impl Pane {
  pub const TASKS: Self = Self::Tasks {
    task: None,
    begun: None,
  };

  pub fn of_task(number: u32, begun: Option<u64>) -> Self {
    Self::Tasks {
      task: Some(number),
      begun,
    }
  }

  /// Each file has a tab of its own. Of all others there is one of a kind, whatever is chosen in it.
  pub fn is_like(&self, other: &Self) -> bool {
    match (self, other) {
      (Self::File { path }, Self::File { path: other }) => path == other,
      _ => mem::discriminant(self) == mem::discriminant(other),
    }
  }

  pub fn key(&self) -> Arc<str> {
    match self {
      Self::Changes { .. } => "changes".into(),
      Self::Proposed { .. } => "proposed".into(),
      Self::File { path } => format!("file-{path}").into(),
      Self::Helpers { .. } => "helpers".into(),
      Self::Tasks { .. } => "tasks".into(),
      Self::Browser => "browser".into(),
      Self::Terminal => "terminal".into(),
    }
  }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Tab {
  pane: Pane,
  came: u64,
  #[serde(skip)]
  kept: Kept,
  #[serde(skip)]
  awaits_its_row: bool,
}

impl Tab {
  fn new(pane: Pane, came: u64) -> Self {
    Self {
      pane,
      came,
      kept: Kept::default(),
      awaits_its_row: false,
    }
  }

  fn chosen_task(&self) -> Option<Choice> {
    match self.pane {
      Pane::Tasks { task, begun } => task.map(|number| Choice {
        number,
        begun,
        awaits_its_row: self.awaits_its_row,
      }),
      _ => None,
    }
  }
}

/// Before all that have been in front, which begin with 1.
const BEHIND: u64 = 0;

/// Of one chat, without the proposed change, which goes with its question.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Tabs {
  all: Vec<Tab>,
  is_open: bool,
  /// By the person. Closed in another way, a page may open it again.
  #[serde(skip)]
  has_pages_put_away: bool,
  /// It was open without a tab as the first one came behind, and goes on so until one comes to the front.
  #[serde(skip)]
  has_none_in_front: bool,
  #[serde(skip)]
  has_a_new_task: bool,
}

impl Tabs {
  fn latest(&self) -> u64 {
    self.all.iter().map(|tab| tab.came).max().unwrap_or_default()
  }

  fn find(&mut self, pane: &Pane) -> Option<&mut Tab> {
    self.all.iter_mut().find(|tab| tab.pane.is_like(pane))
  }

  fn comes(&mut self, pane: Pane, came: u64) {
    match self.find(&pane) {
      Some(tab) => {
        tab.awaits_its_row &= tab.pane == pane;
        (tab.pane, tab.came) = (pane, came);
      }
      None => self.all.push(Tab::new(pane, came)),
    }
  }

  /// The pages have ended with the window in which they were, and a terminal is there again only once it is asked for.
  fn has_lost_what_ends_with_the_window(&mut self) {
    let many = self.all.len();
    self
      .all
      .retain(|tab| !matches!(tab.pane, Pane::Browser | Pane::Terminal));
    self.is_open &= !self.all.is_empty() || many == 0;
  }

  fn is_as_if_never_opened(&self) -> bool {
    self.all.is_empty() && !self.is_open
  }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeptTabs {
  pub of_chats: BTreeMap<ChatId, Tabs>,
  /// By their identity in this window. More than one if the last one has begun and has no number yet.
  pub of_new_chats: BTreeMap<u64, Tabs>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OpenTabs {
  pub tabs: Arc<[Pane]>,
  front: Option<usize>,
  /// It can be open without any tab.
  pub is_open: bool,
  pub has_an_unseen_change: bool,
  pub has_a_new_task: bool,
}

impl OpenTabs {
  /// Also while the pane is put away.
  pub fn front(&self) -> Option<&Pane> {
    self.tabs.get(self.front?)
  }

  pub fn shown(&self) -> Option<&Pane> {
    self.front().filter(|_| self.is_open)
  }
}

#[derive(Clone)]
pub struct Led {
  pub into: Pane,
  pub back_to: ElementRef,
  came_from: CameFrom,
}

#[derive(Clone, Copy)]
struct CameFrom {
  is_another_tab: bool,
  its_tab_had_come: Option<u64>,
}

impl Led {
  pub fn is_from_details(&self) -> bool {
    !matches!(self.into, Pane::Proposed { .. })
  }

  pub fn leaves_another_tab(&self) -> bool {
    self.came_from.is_another_tab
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
  /// Before that nothing is asked, although something may be.
  pub is_read: bool,
  pub open: Vec<u64>,
  pub next: Option<u64>,
  pub decided: Option<u64>,
  pub turn: Option<Turn>,
  pub outlives_turn: bool,
  pub is_written_in: bool,
}

/// The identity is another one once the window has let go of a chat and it comes back. A new chat has no number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChatHere {
  pub identity: u64,
  pub number: Option<ChatId>,
}

pub(crate) enum PagesLeft {
  None,
  WithTheOneInFront,
  /// With the one in front its place among all tabs has gone, and the next one has that in which it was last seen.
  WithOneFromBefore {
    came: u64,
  },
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

pub const PANES: f32 = 400.0;
pub const NARROWEST_PANES: f32 = 320.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Width {
  pub wanted: f32,
  /// The person has dragged the panes into the room of the details. Else the panes get narrower before the details go.
  pub details_give_way: bool,
}

impl Default for Width {
  fn default() -> Self {
    Self {
      wanted: PANES,
      details_give_way: false,
    }
  }
}

#[derive(Clone)]
pub struct Side(Arc<SideInner>);

struct SideInner {
  sidebar: Signal<bool>,
  details: Signal<bool>,
  opened: Signal<OpenTabs>,
  asks: Signal<u64>,
  kept: Signal<Arc<KeptTabs>>,
  width: Signal<Width>,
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
  turned_from_pages: Signal<Option<u64>>,
  terminal_has_the_keys: OnceLock<Box<dyn Fn() -> bool + Send + Sync>>,
}

#[derive(Default)]
struct Stand {
  chat: Option<ChatHere>,
  own: Tabs,
  change: Change,
  is_large: bool,
  opened_by_itself: bool,
  of_chats: BTreeMap<ChatId, Tabs>,
  /// By the identity of the chat, until the runner has given it a number.
  of_new_chats: BTreeMap<u64, Tabs>,
  changes_of_chats: HashMap<ChatId, Change>,
}

#[derive(Default)]
struct Change {
  shown: Option<ShownChange>,
  kept: Option<(u64, Kept)>,
  is_being_read: bool,
  turn: Option<u64>,
  closed_in: Option<Option<u64>>,
  put_behind_in: Option<Option<u64>>,
}

#[derive(Clone, Copy)]
struct ShownChange {
  question: u64,
  opened_by_itself: bool,
  waits: bool,
  came: u64,
  has_opened_the_pane: bool,
  was_in_front: bool,
}

#[derive(Default)]
struct Proposed {
  by: u64,
  shown: Option<Proposal>,
}

struct OnScreen {
  opened: OpenTabs,
  kept: KeptTabs,
  is_large: bool,
  opened_by_itself: bool,
}

impl Default for Side {
  fn default() -> Self {
    Self::with(Signal::new(true), Signal::new(true), Signal::new(Width::default()))
  }
}

impl Side {
  /// Of another computer in the same window: what the person wants of the window holds for all.
  pub fn beside(&self) -> Self {
    let SideInner {
      sidebar,
      details,
      width,
      ..
    } = &*self.0;
    Self::with(sidebar.clone(), details.clone(), width.clone())
  }

  fn with(sidebar: Signal<bool>, details: Signal<bool>, width: Signal<Width>) -> Self {
    let (opened, kept, large) = (
      Signal::new(OpenTabs::default()),
      Signal::new(Arc::<KeptTabs>::default()),
      Signal::new(false),
    );
    let (opened_by_itself, led) = (Signal::new(false), Signal::new(None::<Led>));
    let show = {
      let (opened, kept, large, led) = (opened.clone(), kept.clone(), large.clone(), led.clone());
      let opened_by_itself = opened_by_itself.clone();
      move |on_screen: OnScreen| {
        let shown = on_screen.opened.shown().cloned();
        let is_gone = |led: &Led| !shown.as_ref().is_some_and(|shown| shown.is_like(&led.into));
        let has_gone = led.with_untracked(|led| led.as_ref().is_some_and(is_gone));
        // Another thread can draw between the two, and would lay it over the page as one that the person has opened.
        if on_screen.opened_by_itself {
          set(&opened_by_itself, true);
        }
        set(&opened, on_screen.opened);
        set(&opened_by_itself, on_screen.opened_by_itself);
        set(&kept, on_screen.kept.into());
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
      sidebar,
      details,
      opened,
      asks: Signal::new(0),
      kept,
      width,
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
      turned_from_pages: Signal::new(None),
      terminal_has_the_keys: OnceLock::new(),
    }))
  }

  fn change<R>(&self, change: impl FnOnce(&mut Stand) -> R) -> R {
    self.0.stand.change(|stand| {
      let before = (stand.identity(), stand.own.is_open);
      let answer = change(stand);
      let goes_on = before == (stand.identity(), true);
      stand.opened_by_itself = match goes_on {
        true => stand.opened_by_itself && stand.own.is_open,
        false => stand.was_opened_by_the_change(),
      };
      stand.looks_what_is_in_front();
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

  pub fn opened(&self) -> &Signal<OpenTabs> {
    &self.0.opened
  }

  /// What the person wants for all chats. In a window without room for it the panes are narrower.
  pub fn width(&self) -> &Signal<Width> {
    &self.0.width
  }

  pub fn widen(&self, wanted: f32, details_give_way: bool) {
    let wanted = if wanted.is_finite() { wanted } else { PANES };
    let width = Width {
      wanted: wanted.max(NARROWEST_PANES),
      details_give_way,
    };
    set(&self.0.width, width);
  }

  pub fn large(&self) -> &Signal<bool> {
    &self.0.large
  }

  /// Holds for what has opened the pane. Whatever comes to the front then leaves this as it is until the pane is closed, so that
  /// nothing moves.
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

  /// Names the chat in this window each time the person turns to a tab that holds no page, just before it comes to the front.
  pub(crate) fn turned_from_pages(&self) -> &Signal<Option<u64>> {
    &self.0.turned_from_pages
  }

  fn is_turned_to(&self, pane: &Pane) {
    if *pane != Pane::Browser {
      self.turns_from_pages();
    }
  }

  fn turns_from_pages(&self) {
    let chat = self.0.stand.look(Stand::identity);
    self.0.turned_from_pages.set(Some(chat));
  }

  pub fn open(&self, pane: Pane) {
    self.is_turned_to(&pane);
    self.change(|stand| stand.open(pane));
    self.0.asks.update(|asks| *asks += 1);
  }

  /// To a tab that is there. A change that has come by itself still goes after its turn, while one that was opened stays.
  pub fn goes_to(&self, pane: Pane) {
    self.is_turned_to(&pane);
    self.change(|stand| stand.goes_to(pane));
    self.0.asks.update(|asks| *asks += 1);
  }

  pub fn put_away(&self) {
    self.change(Stand::put_away);
  }

  pub fn bring_back(&self) {
    self.change(|stand| stand.own.is_open = true);
    self.0.asks.update(|asks| *asks += 1);
  }

  pub(crate) fn has_room_beside(&self) -> &Signal<bool> {
    &self.0.has_room_beside
  }

  pub(crate) fn is_of(&self, chat: ChatHere) -> bool {
    self.0.stand.look(|stand| stand.identity() == chat.identity)
  }

  pub(crate) fn lets_a_page_come(&self, chat: ChatHere) -> bool {
    let has_room = self.0.has_room_beside.get_untracked() && !self.is_written_in_terminal();
    self.is_of(chat) && self.0.stand.look(|stand| stand.lets_a_page_come(has_room))
  }

  /// While this says so, nothing comes before the terminal by itself.
  pub(crate) fn asks_whether_terminal_has_the_keys(&self, asks: impl Fn() -> bool + Send + Sync + 'static) {
    let _ = self.0.terminal_has_the_keys.set(Box::new(asks));
  }

  pub(crate) fn is_written_in_terminal(&self) -> bool {
    self.0.terminal_has_the_keys.get().is_some_and(|asks| asks())
  }

  pub(crate) fn a_page_comes(&self, chat: ChatHere) {
    self.change(|stand| {
      if stand.identity() == chat.identity {
        stand.open(Pane::Browser);
      }
    });
  }

  /// The person may have gone to another chat since they asked for it.
  pub(crate) fn opens_in(&self, chat: ChatHere, pane: Pane) {
    match self.is_of(chat) {
      true => self.open(pane),
      false => self.change(|stand| stand.opens_in(chat, pane)),
    }
  }

  pub(crate) fn opens_new_task_in(&self, chat: ChatHere, pane: Pane) {
    let is_here = self.is_of(chat);
    if is_here {
      self.is_turned_to(&pane);
    }
    // At once, for a choice that neither is listed nor awaits its row is forgotten.
    self.change(|stand| {
      stand.opens_in(chat, pane.clone());
      stand.awaits_the_row_of(chat, &pane);
    });
    if is_here {
      self.0.asks.update(|asks| *asks += 1);
    }
  }

  pub(crate) fn closes_in(&self, chat: ChatHere, pane: &Pane) {
    self.change(|stand| stand.closes_in(chat, pane));
  }

  pub(crate) fn has_a_new_task(&self, chat: ChatHere, pane: Pane) {
    self.change(|stand| {
      stand.has_a_new_task(chat, pane.clone());
      stand.awaits_the_row_of(chat, &pane);
    });
  }

  /// `None` if the chat has no tab for them.
  pub(crate) fn task_chosen_in(&self, chat: ChatHere) -> Option<Option<Choice>> {
    self.0.opened.with(|_| ());
    self
      .0
      .stand
      .look(|stand| stand.tab_of(chat, &Pane::TASKS).map(Tab::chosen_task))
  }

  /// Another thread can have chosen another one since then, and that one stays.
  pub(crate) fn forgets_the_task(&self, chat: ChatHere, lost: Choice) {
    self.change(|stand| {
      let tab = stand.tabs_of(chat).find(&Pane::TASKS);
      if let Some(tab) = tab.filter(|tab| tab.chosen_task() == Some(lost)) {
        tab.pane = Pane::TASKS;
      }
    });
  }

  pub(crate) fn has_a_page(&self, chat: ChatHere) {
    self.change(|stand| stand.has_a_page(chat));
  }

  /// `from` may go while the pane is open, and come again.
  pub fn lead_into(&self, pane: Pane, from: &ElementRef) {
    self.is_turned_to(&pane);
    let into = pane.clone();
    let came_from = self.change(|stand| {
      let came_from = stand.comes_from(&pane);
      stand.open(pane);
      came_from
    });
    self.0.asks.update(|asks| *asks += 1);
    self.0.led.set(Some(Led {
      into,
      back_to: from.clone(),
      came_from,
    }));
  }

  pub fn leaves(&self, led: &Led) {
    if led.into == Pane::Browser && led.leaves_another_tab() {
      self.turns_from_pages();
    }
    self.change(|stand| stand.leaves(led));
  }

  pub fn led(&self) -> &Signal<Option<Led>> {
    &self.0.led
  }

  pub fn way_in(&self) -> &ElementRef {
    &self.0.way_in
  }

  /// Another number after every `open`, also after one of what is open already, of which `opened` says nothing.
  pub fn asks(&self) -> &Signal<u64> {
    &self.0.asks
  }

  pub fn close(&self, pane: &Pane) {
    self.change(|stand| stand.close(pane));
  }

  /// `pages` is asked while nothing else can change the tabs, so that whoever comes last goes by what is there then.
  pub(crate) fn goes_with_the_pages(&self, chat: ChatHere, pages: impl FnOnce() -> PagesLeft) {
    let has_room = self.0.has_room_beside.get_untracked();
    self.change(|stand| match pages() {
      PagesLeft::None => stand.closes_in(chat, &Pane::Browser),
      PagesLeft::WithTheOneInFront => stand.goes_on_with_pages(chat, has_room),
      PagesLeft::WithOneFromBefore { came } => {
        stand.goes_on_with_pages(chat, has_room);
        if let Some(pages) = stand.tabs_of(chat).find(&Pane::Browser) {
          pages.came = came;
        }
      }
    });
  }

  pub(crate) fn kept_in(&self, chat: ChatHere, pane: &Pane) -> Kept {
    let kept = self.0.stand.look(|stand| stand.kept_in(chat, pane));
    kept.unwrap_or_default()
  }

  pub(crate) fn forgets_chats(&self, is_gone: impl Fn(ChatId) -> bool) {
    self.change(|stand| {
      stand.of_chats.retain(|chat, _| !is_gone(*chat));
      stand.changes_of_chats.retain(|chat, _| !is_gone(*chat));
      // In the settings the chat that was shown last stays behind them.
      if stand.chat.and_then(|chat| chat.number).is_some_and(&is_gone) {
        (stand.own, stand.change, stand.is_large) = Default::default();
      }
    });
  }

  /// The place of the page in front of the others among all tabs of this chat: the higher, the later one turned to it.
  pub(crate) fn pages_came(&self, chat: ChatHere) -> u64 {
    self.0.stand.look(|stand| stand.pages_came(chat))
  }

  /// In front, whatever is chosen in it. `shows` is for this very one.
  pub fn is_open(&self, pane: &Pane) -> bool {
    let is_like = |shown: &Pane| shown.is_like(pane);
    self.0.opened.with(|opened| opened.shown().is_some_and(is_like))
  }

  pub fn shows(&self, pane: &Pane) -> bool {
    self.0.opened.with(|opened| opened.shown() == Some(pane))
  }

  /// By the window's own numbers, for a new chat has none of the runner.
  pub(crate) fn turn(&self, from: ChatHere, to: ChatHere) {
    self.change(|stand| {
      if from.identity != to.identity {
        stand.turn(from, to);
      }
      stand.chat = Some(to);
    });
    if from.identity != to.identity && self.0.led.with_untracked(Option::is_some) {
      self.0.led.set(None);
    }
  }

  pub(crate) fn follows(&self, proposes: &Proposes) {
    let has_room = self.0.has_room_beside.get_untracked();
    let (has_opened, is_decided) = self.change(|stand| {
      let has_opened = stand.follows(proposes, has_room);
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

  pub fn kept(&self) -> &Signal<Arc<KeptTabs>> {
    &self.0.kept
  }

  pub(crate) fn put(&self, here: ChatHere, mut kept: KeptTabs) {
    let all = kept.of_chats.values_mut().chain(kept.of_new_chats.values_mut());
    all.for_each(Tabs::has_lost_what_ends_with_the_window);
    self.change(|stand| {
      stand.of_chats = kept.of_chats;
      stand.of_new_chats = kept.of_new_chats;
      stand.chat = Some(here);
      stand.own = mem::take(stand.of_another(here));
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
  fn identity(&self) -> u64 {
    self.chat.map_or(0, |chat| chat.identity)
  }

  fn next(&self) -> u64 {
    let change = self.change.shown.map_or(0, |shown| shown.came);
    self.own.latest().max(change) + 1
  }

  fn has_the_change_in_front(&self) -> bool {
    !self.own.has_none_in_front && self.change.is_in_front_of(&self.own)
  }

  fn has_no_tabs(&self) -> bool {
    self.own.all.is_empty() && self.change.shown.is_none()
  }

  fn looks_what_is_in_front(&mut self) {
    self.change.keeps_only_for_what_it_shows();
    self.own.has_pages_put_away &= !self.own.is_open;
    self.own.has_none_in_front &= self.own.is_open && !self.has_no_tabs();
    if matches!(self.opened().shown(), Some(Pane::Tasks { .. })) {
      self.own.has_a_new_task = false;
    }
    if self.own.is_open && !self.own.has_none_in_front {
      self.ranks_what_is_in_front();
    }
    let is_seen = self.own.is_open && self.has_the_change_in_front();
    if let Some(shown) = &mut self.change.shown {
      shown.was_in_front |= is_seen;
    }
  }

  /// A pane can open with tabs that all came behind. Without a rank of its own the one in front would give way to the next of them.
  fn ranks_what_is_in_front(&mut self) {
    if self.next() > BEHIND + 1 {
      return;
    }
    let came = match &mut self.change.shown {
      Some(shown) => Some(&mut shown.came),
      None => self.own.all.last_mut().map(|tab| &mut tab.came),
    };
    if let Some(came) = came {
      *came = BEHIND + 1;
    }
  }

  /// Large it lies over the chat as well.
  fn stands_beside(&self, has_room: bool) -> bool {
    has_room && !(self.is_large && self.own.is_open)
  }

  fn opened(&self) -> OpenTabs {
    let own = self.own.all.iter().map(|tab| (tab.pane.clone(), tab.came));
    let change = self.change.shown.map(|shown| {
      let question = shown.question;
      (Pane::Proposed { question }, shown.came)
    });
    let (tabs, came): (Vec<Pane>, Vec<u64>) = own.chain(change).unzip();
    let tabs_have_tasks = tabs.iter().any(|pane| matches!(pane, Pane::Tasks { .. }));
    let front = came.iter().enumerate().max_by_key(|(_, came)| **came);
    OpenTabs {
      front: front.map(|(at, _)| at).filter(|_| !self.own.has_none_in_front),
      tabs: tabs.into(),
      is_open: self.own.is_open,
      has_an_unseen_change: self
        .change
        .shown
        .is_some_and(|shown| shown.waits && !shown.was_in_front),
      has_a_new_task: self.own.has_a_new_task && tabs_have_tasks,
    }
  }

  fn open(&mut self, pane: Pane) {
    let next = self.next();
    if !matches!(pane, Pane::Proposed { .. }) {
      self.goes_from_the_change();
    }
    let was_in_front = self.own.is_open && self.has_the_change_in_front();
    // It may have been said while there was none.
    self.is_large &= self.own.is_open;
    (self.own.is_open, self.own.has_none_in_front) = (true, false);
    if let Pane::Proposed { question } = pane {
      self.change.is_asked_for(question, next, was_in_front);
      return;
    }
    self.own.comes(pane, next);
  }

  fn goes_to(&mut self, pane: Pane) {
    let opened_by_itself = self.change.shown.is_some_and(|shown| shown.opened_by_itself);
    self.open(pane);
    if let Some(shown) = &mut self.change.shown {
      shown.opened_by_itself = opened_by_itself;
    }
  }

  fn close(&mut self, pane: &Pane) {
    match pane {
      Pane::Proposed { .. } => self.change.is_closed(),
      _ => self.own.all.retain(|tab| !tab.pane.is_like(pane)),
    }
    self.is_closed_without_tabs();
  }

  fn opens_in(&mut self, chat: ChatHere, pane: Pane) {
    if chat.identity == self.identity() {
      self.open(pane);
      return;
    }
    let change = chat.number.and_then(|number| self.changes_of_chats.get(&number));
    let change = change
      .and_then(|change| change.shown)
      .map_or(BEHIND, |shown| shown.came);
    let tabs = self.of_another(chat);
    let came = tabs.latest().max(change) + 1;
    (tabs.is_open, tabs.has_none_in_front) = (true, false);
    tabs.comes(pane, came);
  }

  fn has_a_new_task(&mut self, chat: ChatHere, pane: Pane) {
    let tabs = self.tabs_of(chat);
    match tabs.find(&pane) {
      Some(tab) => tab.pane = pane,
      None => tabs.all.push(Tab::new(pane, BEHIND)),
    }
    tabs.has_a_new_task = true;
  }

  fn awaits_the_row_of(&mut self, chat: ChatHere, pane: &Pane) {
    if let Some(tab) = self.tabs_of(chat).find(pane).filter(|tab| tab.pane == *pane) {
      tab.awaits_its_row = true;
    }
  }

  fn closes_in(&mut self, chat: ChatHere, pane: &Pane) {
    if chat.identity == self.identity() {
      self.close(pane);
      return;
    }
    let change = chat.number.and_then(|number| self.changes_of_chats.get(&number));
    let has_change = change.is_some_and(|change| change.shown.is_some());
    let tabs = self.of_another(chat);
    tabs.all.retain(|tab| !tab.pane.is_like(pane));
    tabs.is_open &= has_change || !tabs.all.is_empty();
    tabs.has_none_in_front &= tabs.is_open;
  }

  fn is_closed_without_tabs(&mut self) {
    if self.has_no_tabs() {
      self.own.is_open = false;
      self.is_large = false;
    }
  }

  fn put_away(&mut self) {
    self.goes_from_the_change();
    self.own.is_open = false;
    self.own.has_pages_put_away = self.own.find(&Pane::Browser).is_some();
  }

  fn goes_from_the_change(&mut self) {
    if self.own.is_open && self.has_the_change_in_front() {
      self.change.is_put_behind();
    }
    if let Some(shown) = &mut self.change.shown {
      shown.has_opened_the_pane = false;
    }
  }

  fn comes_from(&mut self, pane: &Pane) -> CameFrom {
    let its_tab_had_come = match pane {
      Pane::Proposed { .. } => self.change.shown.map(|shown| shown.came),
      _ => self.own.find(pane).map(|tab| tab.came),
    };
    let opened = self.opened();
    CameFrom {
      is_another_tab: opened.shown().is_some_and(|shown| !shown.is_like(pane)),
      its_tab_had_come,
    }
  }

  fn leaves(&mut self, led: &Led) {
    let CameFrom {
      is_another_tab,
      its_tab_had_come,
    } = led.came_from;
    // The page stays, and with it its tab.
    let its_tab_had_come = its_tab_had_come.or((led.into == Pane::Browser).then_some(BEHIND));
    if its_tab_had_come.is_none() {
      self.close(&led.into);
    }
    if !is_another_tab {
      self.put_away();
    }
    let Some(had_come) = its_tab_had_come else { return };
    if let Pane::Proposed { .. } = led.into {
      if is_another_tab {
        self.change.is_put_behind();
      }
      if let Some(shown) = &mut self.change.shown {
        shown.came = had_come;
      }
    } else if let Some(tab) = self.own.find(&led.into) {
      tab.came = had_come;
    }
  }

  fn follows(&mut self, proposes: &Proposes, has_room: bool) -> bool {
    if proposes.chat != self.identity() {
      return false;
    }
    let (had_change, was_in_front) = (self.change.shown, self.has_the_change_in_front());
    let (next, is_seen) = (self.next(), was_in_front && self.own.is_open);
    let was_empty = self.own.is_open && self.has_no_tabs();
    let may_come = !proposes.is_written_in && self.stands_beside(has_room);
    let comes_forward = self.change.follows(proposes, may_come.then_some(next), is_seen);
    if comes_forward {
      // It may have been said while there was none.
      self.is_large &= self.own.is_open;
      if let Some(shown) = &mut self.change.shown {
        shown.has_opened_the_pane |= !self.own.is_open;
      }
      (self.own.is_open, self.own.has_none_in_front) = (true, false);
    }
    self.own.has_none_in_front |= was_empty && !comes_forward;
    if let Some(gone) = had_change.filter(|_| self.change.shown.is_none()) {
      if gone.has_opened_the_pane && was_in_front {
        self.own.is_open = false;
      }
      self.is_closed_without_tabs();
    }
    comes_forward
  }

  fn lets_a_page_come(&self, has_room: bool) -> bool {
    let has_put_them_away = self.own.has_pages_put_away && self.own.all.iter().any(|tab| tab.pane == Pane::Browser);
    self.stands_beside(has_room) && !has_put_them_away
  }

  /// A window can open at the moment in which the last page closes.
  fn goes_on_with_pages(&mut self, chat: ChatHere, has_room: bool) {
    let is_gone = chat.identity == self.identity() && self.own.find(&Pane::Browser).is_none();
    match is_gone && self.lets_a_page_come(has_room) {
      true => self.open(Pane::Browser),
      false => self.has_a_page(chat),
    }
  }

  fn has_a_page(&mut self, chat: ChatHere) {
    let change = match chat.identity == self.identity() {
      true => Some(&self.change),
      false => chat.number.and_then(|number| self.changes_of_chats.get(&number)),
    };
    let has_change = change.is_some_and(|change| change.shown.is_some());
    let tabs = self.tabs_of(chat);
    if tabs.find(&Pane::Browser).is_none() {
      tabs.has_none_in_front |= tabs.is_open && tabs.all.is_empty() && !has_change;
      tabs.all.push(Tab::new(Pane::Browser, BEHIND));
    }
  }

  fn tabs_of(&mut self, chat: ChatHere) -> &mut Tabs {
    match chat.identity == self.identity() {
      true => &mut self.own,
      false => self.of_another(chat),
    }
  }

  fn tab_of(&self, chat: ChatHere, pane: &Pane) -> Option<&Tab> {
    let of_chat = || chat.number.and_then(|number| self.of_chats.get(&number));
    let tabs = match chat.identity == self.identity() {
      true => Some(&self.own),
      // As long as a chat is not turned to, its tabs can still be those of a new one.
      false => self.of_new_chats.get(&chat.identity).or_else(of_chat),
    };
    tabs?.all.iter().find(|tab| tab.pane.is_like(pane))
  }

  fn pages_came(&self, chat: ChatHere) -> u64 {
    self.tab_of(chat, &Pane::Browser).map_or(BEHIND, |tab| tab.came)
  }

  fn kept_in(&self, chat: ChatHere, pane: &Pane) -> Option<Kept> {
    let Pane::Proposed { question } = pane else {
      return self.tab_of(chat, pane).map(|tab| tab.kept.clone());
    };
    let change = match chat.identity == self.identity() {
      true => Some(&self.change),
      false => chat.number.and_then(|number| self.changes_of_chats.get(&number)),
    };
    let (of, kept) = change?.kept.as_ref()?;
    (of == question).then(|| kept.clone())
  }

  fn was_opened_by_the_change(&self) -> bool {
    let has_opened = |shown: ShownChange| shown.opened_by_itself && shown.has_opened_the_pane;
    self.own.is_open && self.change.shown.is_some_and(has_opened)
  }

  fn of_another(&mut self, chat: ChatHere) -> &mut Tabs {
    let before = self.of_new_chats.remove(&chat.identity);
    match chat.number {
      Some(number) => {
        let tabs = self.of_chats.entry(number).or_default();
        if let Some(before) = before {
          *tabs = before;
        }
        tabs
      }
      None => {
        let tabs = self.of_new_chats.entry(chat.identity).or_default();
        *tabs = before.unwrap_or_default();
        tabs
      }
    }
  }

  fn says(&self) -> OnScreen {
    OnScreen {
      kept: self.kept(),
      is_large: self.is_large && self.own.is_open,
      opened_by_itself: self.opened_by_itself,
      opened: self.opened(),
    }
  }

  fn kept(&self) -> KeptTabs {
    let of_chats = self.of_chats.iter().map(|(number, tabs)| {
      let change = self.changes_of_chats.get(number);
      (
        *number,
        change.map_or_else(|| tabs.clone(), |change| change.left_out_of(tabs)),
      )
    });
    let mut kept = KeptTabs {
      of_chats: of_chats.collect(),
      of_new_chats: self.of_new_chats.clone(),
    };
    let own = self.change.left_out_of(&self.own);
    match self.chat.and_then(|chat| chat.number) {
      Some(number) => drop(kept.of_chats.insert(number, own)),
      None => drop(kept.of_new_chats.insert(self.identity(), own)),
    }
    kept.of_chats.retain(|_, tabs| !tabs.is_as_if_never_opened());
    kept.of_new_chats.retain(|_, tabs| !tabs.is_as_if_never_opened());
    kept
  }

  fn turn(&mut self, from: ChatHere, to: ChatHere) {
    let left = mem::take(&mut self.own);
    let has_any = !left.is_as_if_never_opened();
    *self.of_another(from) = left;
    if let Some(from) = from.number.filter(|_| !has_any) {
      self.of_chats.remove(&from);
    }
    self.own = mem::take(self.of_another(to));
    let left = mem::take(&mut self.change);
    if let Some(from) = from.number.filter(|_| !left.is_as_if_never_shown()) {
      self.changes_of_chats.insert(from, left);
    }
    let own = to.number.and_then(|to| self.changes_of_chats.remove(&to));
    self.change = own.unwrap_or_default();
    self.is_large = false;
  }
}

impl Change {
  fn is_as_if_never_shown(&self) -> bool {
    self.shown.is_none() && self.kept.is_none() && self.closed_in.is_none() && self.put_behind_in.is_none()
  }

  fn keeps_only_for_what_it_shows(&mut self) {
    let question = self.shown.map(|shown| shown.question);
    if question.is_none() && self.is_being_read {
      return;
    }
    if self.kept.as_ref().map(|(of, _)| *of) != question {
      self.kept = question.map(|question| (question, Kept::default()));
    }
  }

  fn is_in_front_of(&self, tabs: &Tabs) -> bool {
    let latest = tabs.latest();
    // Of those that were never in front it is the last one.
    self.shown.is_some_and(|shown| shown.came >= latest)
  }

  fn left_out_of(&self, tabs: &Tabs) -> Tabs {
    let mut tabs = tabs.clone();
    // Without the change that has opened it, there is nothing to come back to.
    tabs.is_open &= !tabs.all.is_empty() || self.shown.is_none();
    if self.is_in_front_of(&tabs) && self.shown.is_some_and(|shown| shown.has_opened_the_pane) {
      tabs.is_open = false;
    }
    tabs
  }

  fn is_closed(&mut self) {
    if self.shown.take().is_some() {
      self.closed_in = Some(self.turn);
    }
  }

  fn is_put_behind(&mut self) {
    self.put_behind_in = Some(self.turn);
  }

  fn is_asked_for(&mut self, question: u64, came: u64, was_in_front: bool) {
    let before = self.shown.filter(|shown| shown.question == question);
    let before = before.unwrap_or(ShownChange {
      question,
      opened_by_itself: false,
      waits: true,
      came,
      has_opened_the_pane: false,
      was_in_front: true,
    });
    self.shown = Some(ShownChange {
      came,
      opened_by_itself: before.opened_by_itself && was_in_front,
      ..before
    });
    (self.closed_in, self.put_behind_in) = (None, None);
  }

  /// Whether it has come to the front, for which it needs `came`. One that is seen gives its place to the next.
  fn follows(&mut self, proposes: &Proposes, came: Option<u64>, is_seen: bool) -> bool {
    self.turn = proposes.turn.map(|turn| turn.number);
    self.is_being_read = !proposes.is_read;
    let is_unwanted = self.closed_in == Some(self.turn);
    let stays_behind = self.put_behind_in == Some(self.turn);
    self.shown = self.shown.and_then(|shown| shown.goes_on(proposes));
    let Some(question) = proposes.next.filter(|_| !is_unwanted) else {
      return false;
    };
    let before = self.shown;
    let is_another = before.is_none_or(|before| before.question != question);
    let came = came.filter(|_| is_another && !stays_behind && !(is_seen && before.is_some()));
    let shown = before.unwrap_or(ShownChange {
      question,
      opened_by_itself: true,
      waits: true,
      came: BEHIND,
      has_opened_the_pane: false,
      was_in_front: false,
    });
    self.shown = Some(ShownChange {
      question,
      waits: true,
      came: came.unwrap_or(shown.came),
      was_in_front: shown.was_in_front && !is_another,
      ..shown
    });
    came.is_some()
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
  /// On another computer, where this one's own dialog cannot look.
  ChooseFolder {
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
