use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use lurq::core::{Effect, ElementRef, Signal};
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::Shown;
use simpleharness_link::question::Who;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::signals::{Truth, set};
use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio_util::task::AbortOnDropHandle;
use url::Url;

use crate::known::{Known, OpenChat, lock};
use crate::place::{Pane, Side};
use crate::web::agent::hands::{Hands, REST, Shared, UserNow};
use crate::web::agent::trace::site_of;
use crate::web::rules::{Whose, is_same_page, reachable, typed};
use crate::web::{OnWindow, Page, Stands, Web};

#[derive(Clone)]
pub struct Pages(pub(super) Arc<Inner>);

pub(super) struct Inner {
  web: Arc<dyn Web>,
  pub(super) known: Known,
  side: Side,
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
  pub asks: bool,
  pub is_out: bool,
}

pub struct OfChat {
  identity: u64,
  number: Signal<Option<ChatId>>,
  project: Signal<Option<String>>,
  listed: Signal<Option<Arc<Shown>>>,
  tabs: Signal<Arc<[Tab]>>,
  front: Signal<u64>,
  asks: Signal<u64>,
  asks_seen: AtomicU64,
  before_the_page: ElementRef,
  closing: Signal<Option<Arc<Closing>>>,
  typed_last_at: Mutex<Option<Duration>>,
  open: Truth<Open, InTabs>,
  /// Until the runner has listed a new chat, one that it does not list is not gone.
  was_listed: AtomicBool,
  keeps_chat: Mutex<Option<Arc<()>>>,
  _follows_the_turns: Effect,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Closing {
  /// By their own numbers, for a tab can go elsewhere meanwhile.
  pages: Vec<u64>,
  pub closes_pane: bool,
}

pub(super) struct Found {
  pub page: Arc<dyn Page>,
  pub is_an_agents: bool,
}

/// Nobody sees it yet, and without a tab it ends when it is let go of.
pub(super) struct OfAgent {
  page: Arc<dyn Page>,
  whose: Whose,
  own: Arc<OfChat>,
  chat: OpenChat,
}

impl OfAgent {
  pub fn page(&self) -> &Arc<dyn Page> {
    &self.page
  }
}

struct Open {
  tabs: Vec<Tab>,
  front: u64,
  closing: Option<Arc<Closing>>,
}

struct InTabs {
  tabs: Vec<Tab>,
  front: u64,
  closing: Option<Arc<Closing>>,
}

impl Default for Open {
  fn default() -> Self {
    Self {
      tabs: Vec::new(),
      front: next_number(),
      closing: None,
    }
  }
}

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
  whose: Whose,
  _closes: Option<Arc<Effect>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SignInLasts {
  #[default]
  ForYou,
  ForProject,
  WithPage,
}

impl PartialEq for Tab {
  fn eq(&self, other: &Self) -> bool {
    let is_same = match (&self.page, &other.page) {
      (Some(own), Some(other)) => Arc::ptr_eq(own, other),
      (None, None) => true,
      _ => false,
    };
    is_same && (self.number, self.is_refused, &self.not_started) == (other.number, other.is_refused, &other.not_started)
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
      whose: Whose::Yours,
      _closes: None,
    }
  }

  pub fn lasts(&self) -> SignInLasts {
    match self.whose {
      Whose::Yours => SignInLasts::ForYou,
      Whose::OfProject(_) => SignInLasts::ForProject,
      Whose::AnAgents(_) => SignInLasts::WithPage,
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
  fn put(&mut self, tab: Tab) {
    match self.tabs.iter_mut().find(|own| own.number == tab.number) {
      Some(own) => *own = tab,
      None => self.tabs.push(tab),
    }
  }

  fn take(&mut self, number: u64) -> Option<Tab> {
    let at = self.tabs.iter().position(|tab| tab.number == number)?;
    let gone = self.tabs.remove(at);
    if self.front == number {
      let beside = self.tabs.get(at).or(self.tabs.last());
      self.front = beside.map_or_else(next_number, |tab| tab.number);
    }
    Some(gone)
  }

  fn has_in_front_what_is_asked_about(&self) -> bool {
    let front = self.tabs.iter().find(|tab| tab.number == self.front);
    let front = front.map(|tab| tab.page_number);
    let is_it = |closing: &Arc<Closing>| front.is_some_and(|front| closing.pages.contains(&front));
    self.closing.as_ref().is_some_and(is_it)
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
  fn new(chat: &OpenChat) -> Arc<Self> {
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
      closing: open.closing.clone(),
    };
    let listed = chat.listed.clone();
    let follows = |own: Weak<Self>| {
      Effect::new(move || {
        let over_before = listed.with(turns_are_over_before);
        let tabs = own.upgrade().map(|own| own.tabs.get_untracked());
        let hands = tabs.iter().flat_map(|tabs| tabs.iter().filter_map(Tab::hands));
        hands.for_each(|hands| hands.turns_are_over_before(over_before));
      })
    };
    Arc::new_cyclic(|own| Self {
      identity: chat.identity,
      number: chat.number.clone(),
      project: chat.project.clone(),
      listed: chat.listed.clone(),
      tabs,
      front,
      asks: Signal::new(0),
      asks_seen: AtomicU64::new(0),
      before_the_page: ElementRef::new(),
      closing,
      typed_last_at: Mutex::default(),
      open: Truth::new(open, says, show),
      was_listed: AtomicBool::new(false),
      keeps_chat: Mutex::default(),
      _follows_the_turns: follows(own.clone()),
    })
  }

  /// A question about closing is only about the page in front. Whoever turns to another one does not want to close it now.
  fn change<R>(&self, change: impl FnOnce(&mut Open) -> R) -> R {
    self.open.change(|open| {
      let answer = change(open);
      if !open.has_in_front_what_is_asked_about() {
        open.closing = None;
      }
      answer
    })
  }

  pub fn closing(&self) -> &Signal<Option<Arc<Closing>>> {
    &self.closing
  }

  /// Whoever reads this in `render` renders again once nobody uses them any more.
  pub fn are_to_be_closed(&self) -> Vec<Tab> {
    let Some(closing) = self.closing.get() else {
      return Vec::new();
    };
    let tabs = self.tabs.get();
    let own = tabs.iter().filter(|tab| closing.pages.contains(&tab.page_number));
    own.filter(|tab| tab.is_used()).cloned().collect()
  }

  fn asks_no_more_about_what_nobody_uses(&self) {
    let is_asked = self.closing.with_untracked(Option::is_some);
    let front = self.tab(self.front.get_untracked());
    if is_asked && !front.is_some_and(|front| front.is_used_untracked()) {
      self.asks_no_more();
    }
  }

  fn asks_no_more(&self) {
    self.change(|open| open.closing = None);
  }

  pub fn tabs(&self) -> &Signal<Arc<[Tab]>> {
    &self.tabs
  }

  /// As long as there is no tab, the number that the first one gets.
  pub fn front(&self) -> &Signal<u64> {
    &self.front
  }

  pub fn asks_for_address(&self) -> &Signal<u64> {
    &self.asks
  }

  /// A pane that is drawn anew must not take the focus for what was asked before it.
  pub fn is_asked_anew(&self) -> bool {
    let asks = self.asks.get_untracked();
    self.asks_seen.swap(asks, Ordering::Relaxed) != asks
  }

  pub fn before_the_page(&self) -> &ElementRef {
    &self.before_the_page
  }

  pub fn to_address(&self) {
    self.asks.update(|asks| *asks += 1);
  }

  fn asks_before_closing(&self, used: &[Tab], closes_pane: bool) {
    let Some(first) = used.first() else { return };
    let closing = Closing {
      pages: used.iter().map(|tab| tab.page_number).collect(),
      closes_pane,
    };
    self.change(|open| {
      if !used.iter().any(|tab| tab.number == open.front) {
        open.front = first.number;
      }
      open.closing = Some(Arc::new(closing));
    });
  }

  pub fn is_typed_in(&self, passed: Duration) {
    *lock(&self.typed_last_at) = Some(passed);
  }

  fn is_somebody_busy_there(&self, passed: Duration) -> bool {
    let typed = *lock(&self.typed_last_at);
    let front = self.tab(self.front.get_untracked());
    let hands = front.as_ref().and_then(Tab::hands);
    typed.is_some_and(|typed| passed.saturating_sub(typed) < REST) || hands.is_some_and(|hands| hands.is_in_hand())
  }

  fn tab(&self, number: u64) -> Option<Tab> {
    self
      .tabs
      .with_untracked(|tabs| tabs.iter().find(|tab| tab.number == number).cloned())
  }

  fn lets_go_of_the_chat(&self) {
    if self.tabs.with_untracked(|tabs| tabs.is_empty()) {
      lock(&self.keeps_chat).take();
    }
  }

  pub fn has_page(&self) -> bool {
    self
      .tabs
      .with_untracked(|tabs| tabs.iter().any(|tab| tab.page.is_some()))
  }
}

impl Pages {
  pub fn new(web: Arc<dyn Web>, known: &Known, side: &Side, clock: Clock, runtime: Handle) -> Self {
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
    lock(&pages.0.rules).push(go_with_their_chat);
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
    of_chats.retain(|_, own| Arc::strong_count(own) > 1 || own.tabs.with_untracked(|tabs| !tabs.is_empty()));
    let own = OfChat::new(chat);
    of_chats.insert(chat.identity, own.clone());
    own
  }

  pub fn can_be_shown(&self) -> bool {
    self.0.web.is_installed()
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
      }
    }
  }

  pub fn show(&self, chat: &OpenChat) {
    let own = self.of(chat);
    if !own.has_page() {
      own.to_address();
    }
  }

  pub fn add(&self, chat: &OpenChat) {
    let own = self.of(chat);
    if own.tabs.with_untracked(|tabs| !tabs.is_empty()) {
      own.change(|open| {
        let empty = open.tabs.iter().find(|tab| tab.page.is_none()).map(|tab| tab.number);
        open.front = empty.unwrap_or_else(|| {
          let number = next_number();
          open.tabs.push(Tab::new(number));
          number
        });
      });
    }
    own.to_address();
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
        page.load_again();
      }
      self.bring_to_front(chat, number);
      return;
    }
    let front = own.front.get_untracked();
    let is_used = own.tab(front).is_some_and(|tab| tab.page.is_some());
    let number = if is_used { next_number() } else { front };
    self.go_anew(chat, &own, number, &address);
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
        open.put(tab);
      });
      return false;
    };
    let whose = Whose::of(&address, own.project.get_untracked());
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
      _ => self.go_anew(chat, &own, number, &address),
    }
    true
  }

  pub fn gives_up_what_was_refused(&self, chat: &OpenChat, number: u64) {
    self.of(chat).change(|open| {
      for tab in open.tabs.iter_mut().filter(|tab| tab.number == number) {
        tab.is_refused = false;
      }
    });
  }

  fn go_anew(&self, chat: &OpenChat, own: &Arc<OfChat>, number: u64, address: &Url) {
    let whose = Whose::of(address, own.project.get_untracked());
    let on_window = self.takes_windows(own, &whose);
    let page = self.0.web.open(address, &whose, &on_window);
    let empty = Tab::new(number);
    let tab = Tab {
      not_started: page.is_none().then(|| address.clone()),
      _closes: page
        .as_ref()
        .map(|page| self.closes_by_itself(own, empty.page_number, &**page)),
      page,
      whose,
      ..empty
    };
    lock(&own.keeps_chat).get_or_insert_with(|| chat.keep_open());
    let before = own.change(|open| {
      let before = open.tabs.iter().find(|tab| tab.number == number).cloned();
      open.front = number;
      open.put(tab);
      before
    });
    before.into_iter().for_each(Tab::ends);
    if let Some(page) = own.tab(number).and_then(|tab| tab.page) {
      self.hears_who_is_there(&*page);
    }
    self.looks_who_is_there();
  }

  fn takes_windows(&self, own: &Arc<OfChat>, whose: &Whose) -> OnWindow {
    let (pages, own, whose) = (Arc::downgrade(&self.0), Arc::downgrade(own), whose.clone());
    Arc::new(move |page| {
      let (Some(pages), Some(own)) = (pages.upgrade().map(Self), own.upgrade()) else {
        return false;
      };
      if own.tabs.with_untracked(|tabs| tabs.is_empty()) {
        return false;
      }
      let empty = Tab::new(next_number());
      let number = empty.number;
      pages.hears_who_is_there(&*page);
      let tab = Tab {
        _closes: Some(pages.closes_by_itself(&own, empty.page_number, &*page)),
        page: Some(page),
        whose: whose.clone(),
        ..empty
      };
      own.change(|open| {
        let front = open.tabs.iter().position(|tab| tab.number == open.front);
        open.tabs.insert(front.map_or(0, |front| front + 1), tab);
        open.comes_forward_by_itself(number)
      });
      true
    })
  }

  fn closes_by_itself(&self, own: &Arc<OfChat>, page_number: u64, page: &dyn Page) -> Arc<Effect> {
    let (pages, own) = (Arc::downgrade(&self.0), Arc::downgrade(own));
    let wants = page.wants_to_close().clone();
    Arc::new(Effect::new(move || {
      if wants.get()
        && let Some(pages) = pages.upgrade()
      {
        // Not here, for the page takes this effect with it.
        let closes = closes(Arc::downgrade(&pages), own.clone(), page_number);
        pages.runtime.spawn(closes);
      }
    }))
  }

  pub fn closes_unless_it_is_used(&self, chat: &OpenChat, number: u64, closes_pane: bool) -> bool {
    let own = self.of(chat);
    if let Some(tab) = own.tab(number).filter(Tab::is_used_untracked) {
      own.asks_before_closing(&[tab], closes_pane);
      return false;
    }
    self.close_one(&own, number);
    true
  }

  pub fn may_put_away(&self, chat: &OpenChat) -> bool {
    let own = self.of(chat);
    let tabs = own.tabs.get_untracked();
    let used: Vec<_> = tabs.iter().filter(|tab| tab.is_used_untracked()).cloned().collect();
    own.asks_before_closing(&used, true);
    used.is_empty()
  }

  pub fn keeps_open(&self, chat: &OpenChat) {
    self.of(chat).asks_no_more();
  }

  /// If the turn has ended at that moment nothing is asked any more, and nothing is closed.
  pub fn closes_anyway(&self, chat: &OpenChat) -> Option<Arc<Closing>> {
    let own = self.of(chat);
    own.asks_no_more_about_what_nobody_uses();
    let closing = own.change(|open| open.closing.take())?;
    let tabs = own.tabs.get_untracked();
    let used = tabs.iter().filter(|tab| closing.pages.contains(&tab.page_number));
    let used: Vec<u64> = used
      .filter(|tab| tab.is_used_untracked())
      .map(|tab| tab.number)
      .collect();
    used.into_iter().for_each(|number| self.close_one(&own, number));
    Some(closing)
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
    self
      .all()
      .iter()
      .for_each(|own| own.asks_no_more_about_what_nobody_uses());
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
    let gone = own.change(|open| open.take(number));
    gone.into_iter().for_each(Tab::ends);
    own.lets_go_of_the_chat();
    self.looks_who_is_there();
  }

  fn close_all(&self, own: &OfChat) {
    let gone = own.change(std::mem::take);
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
      (true, Whose::Yours, Some(site)) => Shared::WithAt(site),
      (true, ..) => Shared::With,
    };
    page.hands().shares(shared);
  }

  /// After [`Self::end`], and once nothing draws a page any more.
  pub fn end_the_browser(&self) {
    self.0.web.ends();
  }
}

fn turns_are_over_before(listed: &Option<Arc<Shown>>) -> u64 {
  listed.as_ref().map_or(0, |shown| shown.chat.over_before)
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
              asks: hands.is_asking(),
              is_out: hands.is_taken_over(),
            }),
        );
      }
    }
    all.sort_by_key(|used| (used.chat_in_this_window, used.page));
    all.into()
  }
}

async fn closes(pages: Weak<Inner>, own: Weak<OfChat>, page_number: u64) {
  let (Some(pages), Some(own)) = (pages.upgrade(), own.upgrade()) else {
    return;
  };
  let tabs = own.tabs.get_untracked();
  // Somebody can have sent the tab elsewhere meanwhile.
  if let Some(tab) = tabs.iter().find(|tab| tab.page_number == page_number) {
    Pages(pages).close_one(&own, tab.number);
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
    let tabs = self.of_number(chat)?.tabs.get_untracked();
    let tab = tabs.iter().find(|tab| tab.page_number == page_number)?;
    Some(Found {
      page: tab.page.clone()?,
      is_an_agents: matches!(tab.whose, Whose::AnAgents(_)),
    })
  }

  pub(super) fn shared_from_the_oldest_in(&self, chat: ChatId) -> Vec<(u64, Arc<dyn Page>)> {
    let own = self.of_number(chat);
    let tabs = own.map(|own| own.tabs.get_untracked()).unwrap_or_default();
    let shared = tabs
      .iter()
      .filter(|tab| tab.hands().is_some_and(|hands| hands.is_shared()));
    let shared = shared.filter_map(|tab| Some((tab.page_number, tab.page.clone()?)));
    let mut shared: Vec<_> = shared.collect();
    shared.sort_by_key(|(number, _)| *number);
    shared
  }

  pub(super) fn closes_for_an_agent(&self, chat: ChatId, page_number: u64) {
    let Some(own) = self.of_number(chat) else { return };
    let tabs = own.tabs.get_untracked();
    if let Some(tab) = tabs.iter().find(|tab| tab.page_number == page_number) {
      self.close_one(&own, tab.number);
    }
  }

  pub(super) fn opens_for_an_agent(&self, chat: ChatId, address: &Url) -> Option<OfAgent> {
    let chat = self.0.known.chat(chat);
    let (own, whose) = (self.of(&chat), Whose::an_agents());
    let on_window = self.takes_windows(&own, &whose);
    let page = self.0.web.open(address, &whose, &on_window)?;
    self.hears_who_is_there(&*page);
    Some(OfAgent { page, whose, own, chat })
  }

  /// Whoever is in another page at this moment stays there, for what they type would go nowhere.
  pub(super) fn shows_that_of_an_agent(&self, opened: OfAgent) -> u64 {
    let OfAgent { page, whose, own, chat } = opened;
    lock(&own.keeps_chat).get_or_insert_with(|| chat.keep_open());
    let stays = own.is_somebody_busy_there(self.0.clock.passed());
    let empty = Tab::new(next_number());
    let (number, page_number) = (empty.number, empty.page_number);
    let hands = page.hands().clone();
    let tab = Tab {
      _closes: Some(self.closes_by_itself(&own, page_number, &*page)),
      page: Some(page),
      whose,
      ..empty
    };
    own.change(|open| {
      if stays && open.tabs.is_empty() {
        open.tabs.push(Tab::new(open.front));
      }
      let front = open.tabs.iter().position(|tab| tab.number == open.front);
      open.tabs.insert(front.map_or(open.tabs.len(), |front| front + 1), tab);
      if !stays {
        open.comes_forward_by_itself(number);
      }
    });
    // A turn that has ended while it had no tab has let go of the others only.
    hands.turns_are_over_before(own.listed.with_untracked(turns_are_over_before));
    self.looks_who_is_there();
    self.0.side.opens_by_itself(own.identity, Pane::Browser);
    page_number
  }

  pub(super) fn may_show_where_it_asks(&self, chat: ChatId, page_number: u64) -> bool {
    let Some(own) = self.of_number(chat) else { return true };
    let tabs = own.tabs.get_untracked();
    let Some(tab) = tabs.iter().find(|tab| tab.page_number == page_number) else {
      return true;
    };
    let is_in_front = tab.number == own.front.get_untracked();
    if !is_in_front && own.is_somebody_busy_there(self.0.clock.passed()) {
      return false;
    }
    let is_in_front = own.change(|open| open.comes_forward_by_itself(tab.number));
    if is_in_front {
      self.0.side.opens_by_itself(own.identity, Pane::Browser);
    }
    is_in_front
  }
}
