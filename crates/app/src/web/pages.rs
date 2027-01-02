use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use lurq::core::{Effect, Signal};
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::Shown;
use simpleharness_link::question::Who;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::keys::Keys;
use simpleharness_ui::signals::{Truth, set};
use simpleharness_ui::words::is_on_this_pc;
use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio_util::task::AbortOnDropHandle;
use url::Url;

use crate::chat::asking::may_have_to_decide;
use crate::known::{Known, OpenChat, lock};
use crate::place::{ChatHere, PagesLeft, Pane, Places, Side};
use crate::web::agent::hands::{Because, Hands, Over, REST, Shared, UserNow};
use crate::web::agent::trace::site_of;
use crate::web::keyboard::{Keyboard, Part};
use crate::web::rules::{Whose, is_same_page, reachable, typed};
use crate::web::{OnWindow, Page, Stands, Web};

#[derive(Clone)]
pub struct Pages(pub(super) Arc<Inner>);

pub(super) struct Inner {
  web: Arc<dyn Web>,
  pub(super) known: Known,
  side: Side,
  places: Places,
  keys: Keys,
  pub(super) clock: Clock,
  pub(super) runtime: Handle,
  pub(super) calls: Mutex<HashMap<u64, AbortOnDropHandle<()>>>,
  pub(super) is_over: watch::Sender<bool>,
  of_chats: Mutex<HashMap<u64, Arc<OfChat>>>,
  left_the_screen: Signal<u64>,
  uses: Truth<(), Arc<[Use]>>,
  used: Signal<Arc<[Use]>>,
  rules: Mutex<Vec<Effect>>,
}

/// Also between two calls, as long as the turn runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Use {
  pub chat_in_this_window: u64,
  pub chat: Option<ChatId>,
  pub tab: u64,
  pub page: u64,
  pub who: Who,
  pub is_at_it: bool,
  pub is_named_at_the_page: bool,
  /// Only with a call: a page can ask something while its agent is at work elsewhere.
  pub waits_for_you: bool,
  pub is_out: bool,
}

pub struct OfChat {
  identity: u64,
  number: Signal<Option<ChatId>>,
  profile: Mutex<Option<String>>,
  listed: Signal<Option<Arc<Shown>>>,
  side: Side,
  tabs: Signal<Arc<[Tab]>>,
  front: Signal<u64>,
  keyboard: Keyboard,
  /// The page by its own number, for a tab can go elsewhere meanwhile.
  closing: Signal<Option<u64>>,
  open: Truth<Open, InTabs>,
  /// Until the runner has listed a new chat, one that it does not list is not gone.
  was_listed: AtomicBool,
  keeps_chat: Mutex<Option<Arc<()>>>,
  /// The number is known only once the first message was sent.
  profile_goes_with_it: OnceLock<Effect>,
  _follows_the_turns: Effect,
}

pub(super) struct Found {
  pub page: Arc<dyn Page>,
  pub is_an_agents: bool,
}

/// Nobody sees it yet, and without a tab it ends when it is let go of.
pub(super) struct OfAgent {
  page: Arc<dyn Page>,
  opened: OpenedAs,
  own: Arc<OfChat>,
  chat: OpenChat,
}

impl OfAgent {
  pub fn page(&self) -> &Arc<dyn Page> {
    &self.page
  }
}

#[derive(Clone)]
struct OpenedAs {
  whose: Whose,
  by_an_agent: bool,
}

struct Open {
  tabs: Vec<Tab>,
  front: u64,
  closing: Option<u64>,
  waits: Option<u64>,
  left: u64,
}

struct InTabs {
  tabs: Vec<Tab>,
  front: u64,
  closing: Option<u64>,
}

impl Default for Open {
  fn default() -> Self {
    Self {
      tabs: Vec::new(),
      front: next_number(),
      closing: None,
      waits: None,
      left: 0,
    }
  }
}

/// When one turned from a page, in the order of all tabs of the pane. Of two that came into one place there, such as a page and
/// a window of it, the second number says which was left last.
type LastSeen = (u64, u64);

fn next_number() -> u64 {
  static NEXT: AtomicU64 = AtomicU64::new(1);
  NEXT.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone)]
pub struct Tab {
  pub number: u64,
  pub page: Option<Arc<dyn Page>>,
  /// In a tab one page can come in place of another.
  pub page_number: u64,
  pub is_refused: bool,
  pub not_started: Option<Url>,
  pub is_new: bool,
  whose: Whose,
  is_an_agents: bool,
  last_seen: LastSeen,
  _follows: Option<Arc<[Effect; 2]>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SignInLasts {
  #[default]
  ForYou,
  ForChat,
}

impl PartialEq for Tab {
  fn eq(&self, other: &Self) -> bool {
    let is_same = match (&self.page, &other.page) {
      (Some(own), Some(other)) => Arc::ptr_eq(own, other),
      (None, None) => true,
      _ => false,
    };
    is_same
      && (self.number, self.is_refused, &self.not_started) == (other.number, other.is_refused, &other.not_started)
      && self.is_new == other.is_new
  }
}

impl Tab {
  fn new(number: u64) -> Self {
    Self {
      number,
      page: None,
      page_number: next_number(),
      is_refused: false,
      not_started: None,
      is_new: false,
      whose: Whose::Yours,
      is_an_agents: false,
      last_seen: LastSeen::default(),
      _follows: None,
    }
  }

  pub fn lasts(&self) -> SignInLasts {
    match self.whose {
      Whose::Yours => SignInLasts::ForYou,
      Whose::OfChat(_) => SignInLasts::ForChat,
    }
  }

  pub fn hands(&self) -> Option<&Arc<Hands>> {
    self.page.as_ref().map(|page| page.hands())
  }

  /// Whoever reads this in `render` renders again when it changes.
  pub fn is_used(&self) -> bool {
    self
      .hands()
      .is_some_and(|hands| hands.shown().agent.with(Option::is_some))
  }

  fn is_used_untracked(&self) -> bool {
    let hands = self.hands();
    hands.is_some_and(|hands| hands.shown().agent.with_untracked(Option::is_some))
  }

  fn ends(self) {
    if let Some(hands) = self.hands() {
      hands.is_closed();
    }
  }

  fn is_at(&self, address: &Url) -> bool {
    let is_at = |page: &Arc<dyn Page>| page.address().with_untracked(|own| is_same_page(address, own));
    self.page.as_ref().is_some_and(is_at)
  }
}

impl Open {
  fn put(&mut self, tab: Tab, behind: Option<u64>) {
    if let Some(own) = self.tabs.iter_mut().find(|own| own.number == tab.number) {
      *own = tab;
      return;
    }
    let behind = self.tabs.iter().position(|own| Some(own.number) == behind);
    let at = behind.map_or(self.tabs.len(), |behind| behind + 1);
    self.tabs.insert(at, tab);
  }

  fn take(&mut self, number: u64) -> Option<Tab> {
    let at = self.tabs.iter().position(|tab| tab.number == number)?;
    if self.front == number {
      self.front = self.next_without(number).map_or_else(next_number, |tab| tab.number);
    }
    Some(self.tabs.remove(at))
  }

  fn next_without(&self, number: u64) -> Option<&Tab> {
    let at = self.tabs.iter().position(|tab| tab.number == number);
    let (before, after) = self.tabs.split_at(at.unwrap_or(self.tabs.len()));
    // Of those that nobody has looked at it is the one behind it, or else the one before it.
    let others = before.iter().chain(after.iter().skip(1).rev());
    others.max_by_key(|tab| tab.last_seen)
  }

  fn are_left(&self) -> PagesLeft {
    match self.tabs.is_empty() {
      true => PagesLeft::None,
      false => PagesLeft::WithTheOneInFront,
    }
  }

  fn left_without(&self, number: u64) -> PagesLeft {
    match self.next_without(number) {
      None => PagesLeft::None,
      Some(next) if self.front == number => PagesLeft::WithOneFromBefore { came: next.last_seen.0 },
      Some(_) => PagesLeft::WithTheOneInFront,
    }
  }

  fn has_in_front_what_is_asked_about(&self) -> bool {
    let front = self.tabs.iter().find(|tab| tab.number == self.front);
    self.closing.is_some() && self.closing == front.map(|tab| tab.page_number)
  }

  fn has_what_is_asked_about(&self) -> bool {
    self.tabs.iter().any(|tab| self.closing == Some(tab.page_number))
  }

  /// What nobody has pressed for goes behind a page about which they are asked, and else to the front.
  fn comes_forward_by_itself(&mut self, number: u64) -> bool {
    let comes = self.closing.is_none() || self.front == number;
    if comes {
      self.front = number;
    }
    comes
  }
}

impl OfChat {
  fn new(chat: &OpenChat, side: &Side) -> Arc<Self> {
    let open = Open::default();
    let (tabs, front, closing) = (Signal::new(Arc::default()), Signal::new(open.front), Signal::new(None));
    let show = {
      let (tabs, front, closing) = (tabs.clone(), front.clone(), closing.clone());
      move |now: InTabs| {
        let is_other = tabs.with_untracked(|before: &Arc<[Tab]>| **before != *now.tabs);
        if is_other {
          tabs.set(now.tabs.into());
        }
        set(&front, now.front);
        set(&closing, now.closing);
      }
    };
    let says = |open: &Open| InTabs {
      tabs: open.tabs.clone(),
      front: open.front,
      closing: open.closing,
    };
    let listed = chat.listed.clone();
    let follows = |own: Weak<Self>| {
      Effect::new(move || {
        let over = listed.with(what_is_over);
        let tabs = own.upgrade().map(|own| own.tabs.get_untracked());
        let hands = tabs.iter().flat_map(|tabs| tabs.iter().filter_map(Tab::hands));
        hands.for_each(|hands| hands.are_over(&over));
      })
    };
    Arc::new_cyclic(|own| Self {
      identity: chat.identity,
      number: chat.number.clone(),
      profile: Mutex::default(),
      listed: chat.listed.clone(),
      side: side.clone(),
      tabs,
      front,
      keyboard: Keyboard::default(),
      closing,
      open: Truth::new(open, says, show),
      was_listed: AtomicBool::new(chat.listed.with_untracked(Option::is_some)),
      keeps_chat: Mutex::default(),
      profile_goes_with_it: OnceLock::new(),
      _follows_the_turns: follows(own.clone()),
    })
  }

  /// If it were let go of, nobody could say any more which one it has.
  fn has_a_profile_without_a_number(&self) -> bool {
    lock(&self.profile).is_some() && self.number.with_untracked(Option::is_none)
  }

  fn here(&self) -> ChatHere {
    ChatHere {
      identity: self.identity,
      number: self.number.get_untracked(),
    }
  }

  /// A question about closing is only about the page in front. Whoever turns to another one does not want to close it now.
  fn change<R>(&self, change: impl FnOnce(&mut Open) -> R) -> R {
    // Before the own lock: the side pane asks for the pages while it has its own.
    let came = self.side.pages_came(self.here());
    self.open.change(|open| {
      let before = open.front;
      let answer = change(open);
      if open.front != before {
        open.left += 1;
        let last_seen = (came, open.left);
        let left = open.tabs.iter_mut().filter(|tab| tab.number == before);
        left.for_each(|tab| tab.last_seen = last_seen);
      }
      if !open.has_in_front_what_is_asked_about() {
        if open.has_what_is_asked_about() {
          open.waits = None;
        }
        open.closing = None;
      }
      answer
    })
  }

  pub fn closing(&self) -> &Signal<Option<u64>> {
    &self.closing
  }

  pub fn is_to_be_closed(&self) -> Option<Tab> {
    let closing = self.closing.get()?;
    let tabs = self.tabs.get();
    let own = tabs.iter().find(|tab| tab.page_number == closing);
    own.filter(|tab| tab.is_used()).cloned()
  }

  fn asks_no_more_about_what_nobody_uses(&self) {
    let is_asked = self.closing.with_untracked(Option::is_some);
    let front = self.tab(self.front.get_untracked());
    if is_asked && !front.is_some_and(|front| front.is_used_untracked()) {
      self.asks_no_more();
    }
  }

  /// The question itself goes with the browser, which knows whether it had the focus.
  fn lets_wait_what_came_during_the_question(&self) {
    self.change(|open| {
      if open.closing.is_some() {
        open.waits = None;
      }
    });
  }

  pub fn asks_no_more(&self) {
    self.change(|open| open.closing = None);
  }

  pub fn tabs(&self) -> &Signal<Arc<[Tab]>> {
    &self.tabs
  }

  /// The one that was there last, also while a tab of another kind is in front of it. As long as there is no page, the number
  /// that the first one gets.
  pub fn front(&self) -> &Signal<u64> {
    &self.front
  }

  pub fn keyboard(&self) -> &Keyboard {
    &self.keyboard
  }

  /// To the address where there is no page.
  pub fn leads_the_keyboard_to_the_page(&self) {
    let front = self.tab(self.front.get_untracked());
    match front.is_some_and(|tab| tab.page.is_some()) {
      true => self.keyboard.leads_to_the_page(),
      false => self.keyboard.leads_to_the_address(),
    }
  }

  pub fn leads_the_keyboard_back(&self) {
    match self.keyboard.was_in_the_address_of(self.front.get_untracked()) {
      true => self.keyboard.leads_to_the_address(),
      false => self.leads_the_keyboard_to_the_page(),
    }
  }

  fn asks_before_closing(&self, used: &Tab) {
    self.change(|open| {
      open.front = used.number;
      open.closing = Some(used.page_number);
    });
  }

  /// If another page came to the front then, the next key of the person would go into that one, or nowhere.
  fn is_somebody_busy_there(&self) -> bool {
    let front = self.tab(self.front.get_untracked());
    let hands = front.as_ref().and_then(Tab::hands);
    self.keyboard.is_in_the_pane() || hands.is_some_and(|hands| hands.is_in_hand())
  }

  fn tab(&self, number: u64) -> Option<Tab> {
    self
      .tabs
      .with_untracked(|tabs| tabs.iter().find(|tab| tab.number == number).cloned())
  }

  fn tab_of(&self, page_number: u64) -> Option<Tab> {
    self
      .tabs
      .with_untracked(|tabs| tabs.iter().find(|tab| tab.page_number == page_number).cloned())
  }

  fn sees(&self, number: u64) {
    let is_new = |tab: &Tab| tab.number == number && tab.is_new;
    if self.tabs.with(|tabs| tabs.iter().any(is_new)) {
      self.change(|open| {
        let seen = open.tabs.iter_mut().filter(|tab| tab.number == number);
        seen.for_each(|tab| tab.is_new = false);
      });
    }
  }

  fn is_in_front_with(&self, tab: &Tab, there: fn(&Keyboard) -> bool) -> bool {
    self.front.get_untracked() == tab.number && there(&self.keyboard)
  }

  fn lets_go_of_the_chat(&self) {
    if self.tabs.with_untracked(|tabs| tabs.is_empty()) {
      lock(&self.keeps_chat).take();
    }
  }
}

impl Pages {
  pub fn new(
    web: Arc<dyn Web>,
    known: &Known,
    (side, places): (&Side, &Places),
    keys: &Keys,
    clock: Clock,
    runtime: Handle,
  ) -> Self {
    let used: Signal<Arc<[Use]>> = Signal::new(Arc::default());
    let shows = {
      let used = used.clone();
      move |now| set(&used, now)
    };
    let pages = Self(Arc::new_cyclic(|own: &Weak<Inner>| Inner {
      uses: Truth::new((), finds_uses(own.clone()), shows),
      used,
      web,
      known: known.clone(),
      side: side.clone(),
      places: places.clone(),
      keys: keys.clone(),
      clock,
      runtime,
      calls: Mutex::default(),
      is_over: watch::Sender::new(false),
      of_chats: Mutex::default(),
      left_the_screen: Signal::new(0),
      rules: Mutex::default(),
    }));
    let go_with_their_chat = {
      let (pages, chats) = (Arc::downgrade(&pages.0), known.chats().clone());
      Effect::new(move || {
        let chats = chats.get();
        let Some(pages) = pages.upgrade().map(Self) else { return };
        pages.close_those_of_chats_that_are_gone(|id| chats.iter().any(|shown| shown.chat.id == id));
      })
    };
    let look_like_the_window = {
      let (web, settings) = (pages.0.web.clone(), known.settings().clone());
      Effect::new(move || web.tells_the_theme(settings.with(|settings| settings.general.theme)))
    };
    let profiles_go_with_their_chat = {
      let (pages, there) = (Arc::downgrade(&pages.0), known.there().clone());
      Effect::new(move || {
        let is_told = there.with(Option::is_some);
        if let Some(pages) = pages.upgrade().map(Self).filter(|_| is_told) {
          pages.deletes_the_profiles_without_a_chat();
        }
      })
    };
    let profiles_of_projects_go = {
      let (pages, there) = (Arc::downgrade(&pages.0), known.there().clone());
      let (settings, chats) = (known.settings().clone(), known.chats().clone());
      let named = Mutex::new(None::<BTreeSet<String>>);
      Effect::new(move || {
        let mut projects: BTreeSet<String> = settings.with(|settings| {
          let folders = settings.projects.iter().map(|project| project.folder.clone());
          folders.collect()
        });
        chats.with(|chats| projects.extend(chats.iter().map(|shown| shown.chat.project.clone())));
        let is_told = there.with(Option::is_some);
        let Some(pages) = pages.upgrade().map(Self).filter(|_| is_told) else {
          return;
        };
        let mut named = lock(&named);
        // Old ones can be there although no project is left, so the first look is taken without any.
        let is_the_first = named.is_none();
        let named = named.get_or_insert_default();
        let new: Vec<_> = projects.difference(named).cloned().collect();
        if is_the_first || !new.is_empty() {
          named.extend(new.iter().cloned());
          pages.0.web.deletes_those_of_projects(new);
          pages.deletes_the_profiles_without_a_chat();
        }
      })
    };
    let come_to_the_front = {
      let (pages, shown) = (Arc::downgrade(&pages.0), known.shown().clone());
      Effect::new(move || {
        let chat = shown.get();
        if !may_have_to_decide(&chat)
          && let Some(pages) = pages.upgrade().map(Self)
          && let Some(own) = pages.known_of(&chat)
        {
          pages.brings_what_waits(&own);
        }
      })
    };
    let stays_behind = {
      let (pages, turned) = (Arc::downgrade(&pages.0), side.turned_from_pages().clone());
      Effect::new(move || {
        let chat = turned.get();
        if let Some(pages) = pages.upgrade().map(Self)
          && let Some(own) = chat.and_then(|chat| lock(&pages.0.of_chats).get(&chat).cloned())
        {
          own.lets_wait_what_came_during_the_question();
        }
      })
    };
    let are_seen = {
      let (pages, shown, opened) = (Arc::downgrade(&pages.0), known.shown().clone(), side.opened().clone());
      Effect::new(move || {
        let (chat, has_a_page_in_front) = (
          shown.get(),
          opened.with(|opened| opened.shown() == Some(&Pane::Browser)),
        );
        if let Some(pages) = pages.upgrade().map(Self).filter(|_| has_a_page_in_front)
          && let Some(own) = pages.known_of(&chat)
          // The pane is already that of the next chat while this one is still shown.
          && pages.0.side.is_of(own.here())
        {
          own.sees(own.front.get());
        }
      })
    };
    lock(&pages.0.rules).extend([
      come_to_the_front,
      stays_behind,
      are_seen,
      go_with_their_chat,
      profiles_go_with_their_chat,
      profiles_of_projects_go,
      look_like_the_window,
    ]);
    known.hears_of_pages({
      let pages = Arc::downgrade(&pages.0);
      move |wanted| {
        if let Some(pages) = pages.upgrade().map(Self) {
          pages.is_wanted(wanted);
        }
      }
    });
    pages
  }

  pub fn of(&self, chat: &OpenChat) -> Arc<OfChat> {
    let mut of_chats = lock(&self.0.of_chats);
    if let Some(own) = of_chats.get(&chat.identity) {
      return own.clone();
    }
    of_chats.retain(|_, own| {
      let has_tabs = own.tabs.with_untracked(|tabs| !tabs.is_empty());
      Arc::strong_count(own) > 1 || has_tabs || own.has_a_profile_without_a_number()
    });
    let own = OfChat::new(chat, &self.0.side);
    of_chats.insert(chat.identity, own.clone());
    drop(of_chats);
    own
      .profile_goes_with_it
      .get_or_init(|| self.gives_the_profile_its_number(&own));
    own
  }

  fn known_of(&self, chat: &OpenChat) -> Option<Arc<OfChat>> {
    lock(&self.0.of_chats).get(&chat.identity).cloned()
  }

  /// Whoever calls this in `render` renders again when it changes.
  pub fn has_a_new_one_in(&self, chat: &OpenChat) -> bool {
    let own = self.known_of(chat);
    own.is_some_and(|own| own.tabs.with(|tabs| tabs.iter().any(|tab| tab.is_new)))
  }

  pub fn is_somebody_writing_in(&self, chat: &OpenChat) -> bool {
    self.has_a_page_in_front() && self.known_of(chat).is_some_and(|own| own.keyboard.is_in_the_pane())
  }

  fn has_a_page_in_front(&self) -> bool {
    let opened = self.0.side.opened();
    opened.with_untracked(|opened| opened.shown() == Some(&Pane::Browser))
  }

  pub fn keyboard_goes_on_in(&self, chat: &OpenChat) {
    if let Some(own) = self.known_of(chat) {
      own.keyboard.goes_on_in_the_chat();
    }
  }

  fn gives_the_profile_its_number(&self, own: &Arc<OfChat>) -> Effect {
    let (web, number, own) = (self.0.web.clone(), own.number.clone(), Arc::downgrade(own));
    Effect::new(move || {
      let number = number.get();
      if let Some(own) = own.upgrade()
        && let Some(name) = &*lock(&own.profile)
      {
        web.profiles().belongs_to(name, number);
      }
    })
  }

  fn of_chat(&self, own: &OfChat) -> Whose {
    let mut profile = lock(&own.profile);
    let name = profile.get_or_insert_with(|| self.0.web.profiles().of(own.number.get_untracked()));
    Whose::OfChat(name.clone())
  }

  fn whose(&self, own: &OfChat, address: &Url) -> Whose {
    match is_on_this_pc(address) {
      true => self.of_chat(own),
      false => Whose::Yours,
    }
  }

  fn deletes_the_profiles_without_a_chat(&self) {
    let (web, there) = (self.0.web.clone(), self.0.known.there().clone());
    self.0.runtime.spawn_blocking(move || {
      // Looked up only now: one that has begun meanwhile can have a profile already.
      let is_there = |chat| there.with_untracked(|there| there.as_ref().is_none_or(|there| there.contains(&chat)));
      let over = web.profiles().without_a_chat(is_there);
      over.iter().for_each(|name| web.deletes(name));
    });
  }

  pub fn can_be_shown(&self) -> bool {
    self.0.web.is_installed()
  }

  pub fn lets_agents_in(&self) -> bool {
    self.0.web.lets_agents_in() && self.can_be_shown()
  }

  pub fn left_the_screen(&self) -> &Signal<u64> {
    &self.0.left_the_screen
  }

  fn close_those_of_chats_that_are_gone(&self, is_listed: impl Fn(ChatId) -> bool) {
    for own in self.all() {
      let Some(id) = own.number.get_untracked() else { continue };
      if is_listed(id) {
        own.was_listed.store(true, Ordering::Relaxed);
      } else if own.was_listed.load(Ordering::Relaxed) {
        self.close_all(&own);
        lock(&own.profile).take();
      }
    }
  }

  pub fn show(&self, chat: &OpenChat) {
    let own = self.of(chat);
    own.change(|open| {
      if open.tabs.is_empty() {
        open.tabs.push(Tab::new(open.front));
      }
    });
    keeps(&own, chat);
    let front = own.tab(own.front.get_untracked());
    if front.is_some_and(|tab| tab.page.is_none()) {
      own.keyboard.leads_to_the_address();
    }
  }

  pub fn add(&self, chat: &OpenChat) {
    let own = self.of(chat);
    own.change(|open| {
      let empty = open.tabs.iter().find(|tab| tab.page.is_none()).map(|tab| tab.number);
      open.front = empty.unwrap_or_else(|| {
        let number = next_number();
        open.tabs.push(Tab::new(number));
        number
      });
    });
    keeps(&own, chat);
    own.keyboard.leads_to_the_address();
  }

  pub fn bring_to_front(&self, chat: &OpenChat, number: u64) {
    self.of(chat).change(|open| {
      if open.tabs.iter().any(|tab| tab.number == number) {
        open.front = number;
      }
    });
  }

  pub fn open(&self, chat: &OpenChat, address: &Url) {
    let own = self.of(chat);
    let address = reachable(address.clone());
    let there = own
      .tabs
      .with_untracked(|tabs| tabs.iter().find(|tab| tab.is_at(&address)).cloned());
    if let Some(Tab {
      number,
      page: Some(page),
      ..
    }) = there
    {
      if page.stands().with_untracked(|stands| *stands != Stands::Shown) {
        page.hands().is_touched();
        page.load_again();
      }
      self.bring_to_front(chat, number);
      return;
    }
    let front = own.front.get_untracked();
    let is_used = own.tab(front).is_some_and(|tab| tab.page.is_some());
    let number = if is_used { next_number() } else { front };
    self.go_anew(&own, number, &address, None);
    keeps(&own, chat);
  }

  /// Says whether it goes anywhere.
  pub fn go(&self, chat: &OpenChat, number: u64, text: &str) -> bool {
    let own = self.of(chat);
    let tab = own.tab(number);
    let Some(address) = typed(text) else {
      let mut tab = tab.unwrap_or_else(|| Tab::new(number));
      tab.is_refused = true;
      own.change(|open| {
        open.front = tab.number;
        open.put(tab, None);
      });
      return false;
    };
    let whose = self.whose(&own, &address);
    match tab {
      Some(Tab {
        page: Some(page),
        whose: before,
        ..
      }) if before == whose => {
        self.gives_up_what_was_refused(chat, number);
        page.hands().is_touched();
        page.go(&address);
      }
      // The page stays as it is, with its way back and all that is written in it.
      Some(Tab { page: Some(_), .. }) => {
        self.gives_up_what_was_refused(chat, number);
        self.go_anew(&own, next_number(), &address, Some(number));
      }
      _ => self.go_anew(&own, number, &address, None),
    }
    keeps(&own, chat);
    true
  }

  pub fn lose_the_keyboard_to_a_press(&self, chat: &OpenChat, keys: &Keys, at: (f32, f32)) -> bool {
    let Some(own) = self.known_of(chat) else { return false };
    own.keyboard.hears_a_press_at(at);
    if !own.keyboard.goes_with_a_press_at(at) {
      return false;
    }
    // As it closes, a color picker gives what was chosen in it.
    keys.close_all_menus();
    let is_drawn = own.keyboard.is_in(Part::Opened);
    own.keyboard.leaves(Part::Opened);
    if let Some(page) = own.tab(own.front.get_untracked()).and_then(|tab| tab.page) {
      page.has_the_keyboard(own.keyboard.is_with_the_page());
      if let Some(opened) = page.opens().get_untracked().filter(|_| !is_drawn) {
        page.chooses(opened.number, None);
      }
    }
    // Even a right or middle press takes the focus to the address by itself.
    !own.keyboard.is_on_address(at)
  }

  pub fn gives_up_what_was_refused(&self, chat: &OpenChat, number: u64) {
    self.of(chat).change(|open| {
      for tab in open.tabs.iter_mut().filter(|tab| tab.number == number) {
        tab.is_refused = false;
      }
    });
  }

  fn go_anew(&self, own: &Arc<OfChat>, number: u64, address: &Url, behind: Option<u64>) {
    let whose = self.whose(own, address);
    let tab = self.tab_at(own, number, address, whose);
    let before = own.change(|open| {
      let before = open.tabs.iter().find(|tab| tab.number == number).cloned();
      open.front = number;
      open.put(tab, behind);
      before
    });
    drop(before);
  }

  fn tab_at(&self, own: &Arc<OfChat>, number: u64, address: &Url, whose: Whose) -> Tab {
    let opened = OpenedAs {
      whose: whose.clone(),
      by_an_agent: false,
    };
    let page = self.0.web.open(address, &whose, &self.takes_windows(own, opened));
    let empty = Tab::new(number);
    Tab {
      not_started: page.is_none().then(|| address.clone()),
      _follows: page.as_ref().map(|page| self.follows(own, empty.page_number, &**page)),
      page,
      whose,
      ..empty
    }
  }

  fn takes_windows(&self, own: &Arc<OfChat>, opened: OpenedAs) -> OnWindow {
    let (pages, own) = (Arc::downgrade(&self.0), Arc::downgrade(own));
    Arc::new(move |page| {
      let (Some(pages), Some(own)) = (pages.upgrade().map(Self), own.upgrade()) else {
        return false;
      };
      let empty = Tab::new(next_number());
      let number = empty.number;
      let tab = Tab {
        _follows: Some(pages.follows(&own, empty.page_number, &*page)),
        page: Some(page),
        whose: opened.whose.clone(),
        is_an_agents: opened.by_an_agent,
        ..empty
      };
      let refused = own.change(|open| {
        if open.tabs.is_empty() {
          return Some(tab);
        }
        let front = open.tabs.iter().position(|tab| tab.number == open.front);
        open.tabs.insert(front.map_or(0, |front| front + 1), tab);
        open.comes_forward_by_itself(number);
        None
      });
      refused.is_none()
    })
  }

  fn follows(&self, own: &Arc<OfChat>, page_number: u64, page: &dyn Page) -> Arc<[Effect; 2]> {
    self.hears_who_is_there(page);
    Arc::new([
      self.closes_by_itself(own, page_number, page),
      keeps_agents_out_while_it_asks(page),
    ])
  }

  fn closes_by_itself(&self, own: &Arc<OfChat>, page_number: u64, page: &dyn Page) -> Effect {
    let (pages, own) = (Arc::downgrade(&self.0), Arc::downgrade(own));
    let wants = page.wants_to_close().clone();
    Effect::new(move || {
      if wants.get()
        && let Some(pages) = pages.upgrade()
      {
        // Not here, for the page takes this effect with it.
        let closes = closes(Arc::downgrade(&pages), own.clone(), page_number);
        pages.runtime.spawn(closes);
      }
    })
  }

  pub fn closes_unless_it_is_used(&self, chat: &OpenChat, number: u64) -> bool {
    let own = self.of(chat);
    if let Some(tab) = own.tab(number).filter(Tab::is_used_untracked) {
      own.asks_before_closing(&tab);
      return false;
    }
    self.close_one(&own, number);
    true
  }

  pub fn keeps_open(&self, chat: &OpenChat) {
    let own = self.of(chat);
    own.asks_no_more();
    self.brings_what_waits_if_nobody_decides(&own);
  }

  /// Whether it was there.
  pub fn dismisses_the_question(&self, chat: &OpenChat) -> bool {
    let own = self.of(chat);
    own.asks_no_more_about_what_nobody_uses();
    let is_asked = own.closing.with_untracked(Option::is_some);
    if is_asked {
      self.keeps_open(chat);
    }
    is_asked
  }

  /// If the turn has ended at that moment nothing is asked any more, and nothing is closed.
  pub fn closes_anyway(&self, chat: &OpenChat) {
    let own = self.of(chat);
    own.asks_no_more_about_what_nobody_uses();
    let closing = own.change(|open| open.closing.take());
    if let Some(tab) = closing.and_then(|page| own.tab_of(page)) {
      self.close_one(&own, tab.number);
    }
  }

  pub fn asks_nothing_more(&self) {
    self.all().iter().for_each(|own| own.asks_no_more());
  }

  pub fn used(&self) -> &Signal<Arc<[Use]>> {
    &self.0.used
  }

  /// Not while something of a page is locked.
  fn looks_who_is_there(&self) {
    self.0.uses.change(|()| ());
    for own in self.all() {
      own.asks_no_more_about_what_nobody_uses();
      self.brings_what_waits_if_nobody_decides(&own);
    }
  }

  fn hears_who_is_there(&self, page: &dyn Page) {
    let pages = Arc::downgrade(&self.0);
    page.hands().tells(move || {
      if let Some(pages) = pages.upgrade().map(Self) {
        pages.looks_who_is_there();
      }
    });
  }

  fn all(&self) -> Vec<Arc<OfChat>> {
    lock(&self.0.of_chats).values().cloned().collect()
  }

  fn close_one(&self, own: &OfChat, number: u64) {
    self.pane_goes_with(own, |open| open.left_without(number));
    let (gone, next) = own.change(|open| {
      let left = open.left_without(number);
      let gone = open.take(number);
      (gone, (left, open.front))
    });
    self.pane_goes_with(own, |open| match next {
      (left @ PagesLeft::WithOneFromBefore { .. }, front) if open.front == front && !open.tabs.is_empty() => left,
      _ => open.are_left(),
    });
    gone.into_iter().for_each(Tab::ends);
    own.lets_go_of_the_chat();
    self.looks_who_is_there();
  }

  /// To be called before it goes without a press. Ctrl can be down already, and its Enter would allow something in the chat.
  fn takes_the_keys_of(&self, own: &OfChat, number: u64) {
    if own.front.get_untracked() == number && self.has_the_keys(own) {
      self.0.keys.have_lost_what_they_were_for();
    }
  }

  /// The same for a page that stays, but may go behind what comes by itself.
  pub fn lose_the_keys_if_hidden(&self, chat: &OpenChat, by: impl FnOnce()) {
    let had_them = self.known_of(chat).is_some_and(|own| self.has_the_keys(&own));
    by();
    if had_them && !self.has_a_page_in_front() {
      self.0.keys.have_lost_what_they_were_for();
    }
  }

  fn has_the_keys(&self, own: &OfChat) -> bool {
    let is_shown = self
      .0
      .known
      .shown()
      .with_untracked(|shown| shown.identity == own.identity);
    // Each computer has a chat that it showed last, and the keys are for the one in front.
    let is_shown = is_shown && self.0.places.are_shown();
    is_shown && self.has_a_page_in_front() && (own.keyboard.was_last_in_the_pane() || own.keyboard.is_in_the_pane())
  }

  /// Said before a page goes, for another thread can draw between the two, and after it, for others come and go meanwhile.
  fn pane_goes_with(&self, own: &OfChat, left: impl FnOnce(&Open) -> PagesLeft) {
    self.0.side.goes_with_the_pages(own.here(), || own.open.look(left));
  }

  fn close_all(&self, own: &OfChat) {
    self.pane_goes_with(own, |_| PagesLeft::None);
    let gone = own.change(std::mem::take);
    self.pane_goes_with(own, Open::are_left);
    gone.tabs.into_iter().for_each(Tab::ends);
    own.lets_go_of_the_chat();
    self.looks_who_is_there();
  }

  pub fn end(&self) {
    self.0.is_over.send_replace(true);
    self.all().iter().for_each(|own| self.close_all(own));
  }

  pub fn shares(&self, chat: &OpenChat, number: u64, shares: bool) {
    let own = self.of(chat);
    let tab = own.tab(number);
    let Some((page, whose)) = tab.and_then(|tab| Some((tab.page?, tab.whose))) else {
      return;
    };
    let site = page.address().with_untracked(|address| site_of(address));
    let shared = match (shares, whose, site) {
      (false, ..) | (true, Whose::Yours, None) => Shared::Not,
      (true, Whose::Yours, Some(site)) => Shared::OnlyAt(site),
      (true, ..) => Shared::With,
    };
    page.hands().shares(shared);
  }

  /// After [`Self::end`], and once nothing draws a page any more.
  pub fn end_the_browser(&self) {
    self.0.web.ends();
  }

  pub fn begin_again(&self) {
    self.0.web.begins_again();
    self.0.is_over.send_replace(false);
  }
}

fn what_is_over(listed: &Option<Arc<Shown>>) -> Over {
  let over = |shown: &Arc<Shown>| Over {
    before: shown.chat.over_before,
    but_for: shown.chat.still_open.clone(),
  };
  listed.as_ref().map(over).unwrap_or_default()
}

fn finds_uses(pages: Weak<Inner>) -> impl Fn(&()) -> Arc<[Use]> + Send + Sync {
  move |()| {
    let Some(pages) = pages.upgrade().map(Pages) else {
      return Arc::default();
    };
    let mut all = Vec::new();
    for own in pages.all() {
      for tab in own.tabs.get_untracked().iter() {
        let Some(hands) = tab.hands() else { continue };
        let users = hands.users_by_last_use();
        let last = users.len().saturating_sub(1);
        all.extend(
          users
            .into_iter()
            .enumerate()
            .map(|(at, UserNow { who, is_at_it })| Use {
              chat_in_this_window: own.identity,
              chat: own.number.get_untracked(),
              tab: tab.number,
              page: tab.page_number,
              who,
              is_at_it,
              is_named_at_the_page: at == last,
              waits_for_you: is_at_it && hands.waits_for_the_person(),
              is_out: hands.is_taken_over(),
            }),
        );
      }
    }
    all.sort_by_key(|used| (used.chat_in_this_window, used.page));
    all.into()
  }
}

fn keeps_agents_out_while_it_asks(page: &dyn Page) -> Effect {
  let (asks, opens, saves) = (page.asks().clone(), page.opens().clone(), page.saves().clone());
  let (hands, kept_out) = (page.hands().clone(), Mutex::new([None, None]));
  Effect::new(move || {
    // Each of them is read, or the effect would not hear of the others.
    let asks = asks.with(Option::is_some) | saves.with(Option::is_some);
    let has_something_open = opens.with(Option::is_some);
    let [asking, open] = &mut *lock(&kept_out);
    for (is_so, own, because) in [
      (asks, asking, Because::AsksThePerson),
      (has_something_open, open, Because::HasSomethingOpen),
    ] {
      if is_so != own.is_some() {
        *own = is_so.then(|| hands.keeps_agents_out(because));
      }
    }
  })
}

fn keeps(own: &OfChat, chat: &OpenChat) {
  lock(&own.keeps_chat).get_or_insert_with(|| chat.keep_open());
}

async fn closes(pages: Weak<Inner>, own: Weak<OfChat>, page_number: u64) {
  loop {
    let writes_on = {
      let (Some(pages), Some(own)) = (pages.upgrade().map(Pages), own.upgrade()) else {
        return;
      };
      let Some(tab) = own.tab_of(page_number) else { return };
      // Somebody can have sent it elsewhere meanwhile.
      if !tab
        .page
        .as_ref()
        .is_some_and(|page| page.wants_to_close().get_untracked())
      {
        return;
      }
      if !own.is_in_front_with(&tab, |keyboard| keyboard.is_in(Part::Address)) {
        pages.takes_the_keys_of(&own, tab.number);
        pages.close_one(&own, tab.number);
        return;
      }
      pages.0.clock.after(REST)
    };
    writes_on.await;
  }
}

impl Pages {
  pub(super) fn all_hands(&self, does: impl Fn(&Hands)) {
    for own in self.all() {
      let tabs = own.tabs.get_untracked();
      tabs.iter().filter_map(Tab::hands).for_each(|hands| does(hands));
    }
  }

  fn of_number(&self, chat: ChatId) -> Option<Arc<OfChat>> {
    let is_it = |own: &Arc<OfChat>| own.number.get_untracked() == Some(chat);
    self.all().into_iter().find(is_it)
  }

  pub(super) fn found(&self, chat: ChatId, page_number: u64) -> Option<Found> {
    let tab = self.of_number(chat)?.tab_of(page_number)?;
    Some(Found {
      page: tab.page?,
      is_an_agents: tab.is_an_agents,
    })
  }

  pub(super) fn shared_from_the_oldest_in(&self, chat: ChatId) -> Vec<(u64, Arc<dyn Page>)> {
    let own = self.of_number(chat);
    let tabs = own.map(|own| own.tabs.get_untracked()).unwrap_or_default();
    let is_shared = |page: &Arc<dyn Page>| page.address().with_untracked(|at| page.hands().is_shared_at(at));
    let pages = tabs.iter().filter_map(|tab| Some((tab.page_number, tab.page.clone()?)));
    let mut shared: Vec<_> = pages.filter(|(_, page)| is_shared(page)).collect();
    shared.sort_by_key(|(number, _)| *number);
    shared
  }

  pub(super) fn closes_for_an_agent(&self, chat: ChatId, page_number: u64) {
    let Some(own) = self.of_number(chat) else { return };
    if let Some(tab) = own.tab_of(page_number) {
      self.takes_the_keys_of(&own, tab.number);
      let had_the_keyboard = own.is_in_front_with(&tab, Keyboard::is_in_the_pane);
      if had_the_keyboard {
        own.keyboard.leaves_the_pane();
      }
      self.close_one(&own, tab.number);
      if had_the_keyboard {
        // The page behind it nobody has pressed.
        self.0.places.to_message_box();
      }
    }
  }

  pub(super) fn has_the_keyboard(&self, chat: ChatId, page_number: u64, there: fn(&Keyboard) -> bool) -> bool {
    let own = self.of_number(chat);
    own.is_some_and(|own| {
      let tab = own.tab_of(page_number);
      tab.is_some_and(|tab| own.is_in_front_with(&tab, there))
    })
  }

  pub(super) fn opens_for_an_agent(&self, chat: ChatId, address: &Url) -> Option<OfAgent> {
    let chat = self.0.known.chat(chat);
    let own = self.of(&chat);
    let opened = OpenedAs {
      whose: self.of_chat(&own),
      by_an_agent: true,
    };
    let on_window = self.takes_windows(&own, opened.clone());
    let page = self.0.web.open(address, &opened.whose, &on_window)?;
    self.hears_who_is_there(&*page);
    Some(OfAgent {
      page,
      opened,
      own,
      chat,
    })
  }

  pub(super) fn shows_that_of_an_agent(&self, opened: OfAgent) -> u64 {
    let OfAgent {
      page,
      opened: OpenedAs { whose, by_an_agent },
      own,
      chat,
    } = opened;
    keeps(&own, &chat);
    let empty = Tab::new(next_number());
    let (number, page_number) = (empty.number, empty.page_number);
    let hands = page.hands().clone();
    let tab = Tab {
      _follows: Some(self.follows(&own, page_number, &*page)),
      page: Some(page),
      whose,
      is_an_agents: by_an_agent,
      is_new: true,
      ..empty
    };
    own.change(|open| {
      let front = open.tabs.iter().position(|tab| tab.number == open.front);
      open.tabs.insert(front.map_or(open.tabs.len(), |front| front + 1), tab);
      if open.tabs.len() == 1 {
        open.front = number;
      }
      open.waits = Some(number);
    });
    // A turn that has ended while it had no tab has let go of the others only.
    hands.are_over(&own.listed.with_untracked(what_is_over));
    self.looks_who_is_there();
    self.0.side.has_a_page(own.here());
    page_number
  }

  fn brings_what_waits_if_nobody_decides(&self, own: &OfChat) {
    let chat = self.0.known.shown().get_untracked();
    if chat.identity == own.identity && !may_have_to_decide(&chat) {
      self.brings_what_waits(own);
    }
  }

  /// One that may not come stays behind, and its tab has a dot until somebody turns to it.
  fn brings_what_waits(&self, own: &OfChat) {
    // The answer to the question about closing looks at it again.
    if own
      .open
      .look(|open| open.waits.is_none() || (open.closing.is_some() && open.waits != Some(open.front)))
    {
      return;
    }
    let number = own.change(|open| open.waits.take());
    let Some(tab) = number.and_then(|number| own.tab(number)).filter(|tab| tab.is_new) else {
      return;
    };
    if own.front.get_untracked() != tab.number && own.is_somebody_busy_there() {
      return;
    }
    let may_come = self.0.side.lets_a_page_come(own.here());
    if !may_come && self.has_a_page_in_front() {
      return;
    }
    if own.change(|open| open.comes_forward_by_itself(tab.number)) && may_come {
      self.0.side.a_page_comes(own.here());
    }
  }

  pub(super) fn may_show_where_it_asks(&self, chat: ChatId, page_number: u64) -> bool {
    let Some(own) = self.of_number(chat) else { return true };
    let Some(tab) = own.tab_of(page_number) else {
      return true;
    };
    let is_in_front = tab.number == own.front.get_untracked();
    if !is_in_front && own.is_somebody_busy_there() {
      return false;
    }
    own.change(|open| open.comes_forward_by_itself(tab.number))
  }
}
