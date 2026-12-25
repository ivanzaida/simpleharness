use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

use lurq::core::{Effect, ElementRef, Signal};
use simpleharness_link::chat::ChatId;
use simpleharness_ui::signals::{Truth, set};
use tokio::runtime::Handle;
use url::Url;

use crate::known::{Known, OpenChat, lock};
use crate::web::rules::{Whose, is_same_page, reachable, typed};
use crate::web::{OnWindow, Page, Stands, Web};

/// Those of all chats, for they go on while nobody looks at them.
#[derive(Clone)]
pub struct Pages(Arc<Inner>);

struct Inner {
  web: Arc<dyn Web>,
  runtime: Handle,
  of_chats: Mutex<HashMap<u64, Arc<OfChat>>>,
  left_the_screen: Signal<u64>,
  rules: Mutex<Vec<Effect>>,
}

pub struct OfChat {
  number: Signal<Option<ChatId>>,
  project: Signal<Option<String>>,
  tabs: Signal<Arc<[Tab]>>,
  front: Signal<u64>,
  asks: Signal<u64>,
  asks_seen: AtomicU64,
  way_in: ElementRef,
  open: Truth<Open, (Vec<Tab>, u64)>,
  /// Until the runner has listed a new chat, one that it does not list is not gone.
  was_listed: AtomicBool,
  keeps_chat: Mutex<Option<Arc<()>>>,
}

struct Open {
  tabs: Vec<Tab>,
  front: u64,
}

impl Default for Open {
  fn default() -> Self {
    Self {
      tabs: Vec::new(),
      front: next_number(),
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
  /// `None` for one that goes nowhere yet.
  pub page: Option<Arc<dyn Page>>,
  /// Of this very page. In a tab one can come in place of another.
  pub page_number: u64,
  pub is_refused: bool,
  /// Where it was to go when nothing could be started that shows it.
  pub not_started: Option<Url>,
  whose: Whose,
  _closes: Option<Arc<Effect>>,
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
}

impl OfChat {
  fn new(chat: &OpenChat) -> Self {
    let open = Open::default();
    let (tabs, front) = (Signal::new(Arc::default()), Signal::new(open.front));
    let show = {
      let (tabs, front) = (tabs.clone(), front.clone());
      move |(open, in_front): (Vec<Tab>, u64)| {
        let is_other = tabs.with_untracked(|before: &Arc<[Tab]>| **before != *open);
        if is_other {
          tabs.set(open.into());
        }
        set(&front, in_front);
      }
    };
    Self {
      number: chat.number.clone(),
      project: chat.project.clone(),
      tabs,
      front,
      asks: Signal::new(0),
      asks_seen: AtomicU64::new(0),
      way_in: ElementRef::new(),
      open: Truth::new(open, |open| (open.tabs.clone(), open.front), show),
      was_listed: AtomicBool::new(false),
      keeps_chat: Mutex::default(),
    }
  }

  pub fn tabs(&self) -> &Signal<Arc<[Tab]>> {
    &self.tabs
  }

  /// As long as there is no tab, the number that the first one gets.
  pub fn front(&self) -> &Signal<u64> {
    &self.front
  }

  /// Another number each time that somebody is to type an address.
  pub fn asks_for_address(&self) -> &Signal<u64> {
    &self.asks
  }

  /// A pane that is drawn anew must not take the focus for what was asked before it.
  pub fn is_asked_anew(&self) -> bool {
    let asks = self.asks.get_untracked();
    self.asks_seen.swap(asks, Ordering::Relaxed) != asks
  }

  /// Before the page that is in front.
  pub fn way_in(&self) -> &ElementRef {
    &self.way_in
  }

  pub fn to_address(&self) {
    self.asks.update(|asks| *asks += 1);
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
  pub fn new(web: Arc<dyn Web>, known: &Known, runtime: Handle) -> Self {
    let pages = Self(Arc::new(Inner {
      web,
      runtime,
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
    pages
  }

  pub fn of(&self, chat: &OpenChat) -> Arc<OfChat> {
    let mut of_chats = lock(&self.0.of_chats);
    if let Some(own) = of_chats.get(&chat.identity) {
      return own.clone();
    }
    of_chats.retain(|_, own| Arc::strong_count(own) > 1 || own.tabs.with_untracked(|tabs| !tabs.is_empty()));
    let own = Arc::new(OfChat::new(chat));
    of_chats.insert(chat.identity, own.clone());
    own
  }

  /// Another number each time that a page is drawn no longer.
  pub fn left_the_screen(&self) -> &Signal<u64> {
    &self.0.left_the_screen
  }

  fn close_those_of_chats_that_are_gone(&self, is_listed: impl Fn(ChatId) -> bool) {
    let all: Vec<_> = lock(&self.0.of_chats).values().cloned().collect();
    for own in all {
      let Some(id) = own.number.get_untracked() else { continue };
      if is_listed(id) {
        own.was_listed.store(true, Ordering::Relaxed);
      } else if own.was_listed.load(Ordering::Relaxed) {
        self.close_all(&own);
      }
    }
  }

  /// To type an address, unless there is a page already.
  pub fn show(&self, chat: &OpenChat) {
    let own = self.of(chat);
    if !own.has_page() {
      own.to_address();
    }
  }

  pub fn add(&self, chat: &OpenChat) {
    let own = self.of(chat);
    if own.tabs.with_untracked(|tabs| !tabs.is_empty()) {
      own.open.change(|open| {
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
    self.of(chat).open.change(|open| {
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

  /// What is typed decides anew whose page it is. Says whether it goes anywhere.
  pub fn go(&self, chat: &OpenChat, number: u64, text: &str) -> bool {
    let own = self.of(chat);
    let tab = own.tab(number);
    let Some(address) = typed(text) else {
      let mut tab = tab.unwrap_or_else(|| Tab::new(number));
      tab.is_refused = true;
      own.open.change(|open| {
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
        page.go(&address);
      }
      _ => self.go_anew(chat, &own, number, &address),
    }
    true
  }

  pub fn gives_up_what_was_refused(&self, chat: &OpenChat, number: u64) {
    self.of(chat).open.change(|open| {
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
    let before = own.open.change(|open| {
      let before = open.tabs.iter().find(|tab| tab.number == number).cloned();
      open.front = number;
      open.put(tab);
      before
    });
    drop(before);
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
      let tab = Tab {
        _closes: Some(pages.closes_by_itself(&own, empty.page_number, &*page)),
        page: Some(page),
        whose: whose.clone(),
        ..empty
      };
      own.open.change(|open| {
        let front = open.tabs.iter().position(|tab| tab.number == open.front);
        open.tabs.insert(front.map_or(0, |front| front + 1), tab);
        open.front = number;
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

  pub fn close(&self, chat: &OpenChat, number: u64) {
    self.close_one(&self.of(chat), number);
  }

  fn close_one(&self, own: &OfChat, number: u64) {
    let gone = own.open.change(|open| open.take(number));
    drop(gone);
    own.lets_go_of_the_chat();
  }

  fn close_all(&self, own: &OfChat) {
    let gone = own.open.change(std::mem::take);
    drop(gone);
    own.lets_go_of_the_chat();
  }

  pub fn end(&self) {
    let all: Vec<_> = lock(&self.0.of_chats).values().cloned().collect();
    all.iter().for_each(|own| self.close_all(own));
  }

  /// After [`Self::end`], and once nothing draws a page any more.
  pub fn end_the_browser(&self) {
    self.0.web.ends();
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
