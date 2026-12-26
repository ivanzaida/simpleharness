use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use lurq::core::{Effect, Signal};
use simpleharness_link::chat::ChatId;
use simpleharness_ui::keys::Keys;
use simpleharness_ui::signals::{Truth, set};
use tokio::runtime::Handle;
use url::Url;

use crate::known::{Known, OpenChat, lock};
use crate::web::keyboard::{Keyboard, Part};
use crate::web::rules::{Whose, is_same_page, reachable, typed};
use crate::web::{OnWindow, Page, Stands, Web};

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
  keyboard: Keyboard,
  open: Truth<Open, (Vec<Tab>, u64)>,
  /// Until the runner has listed a new chat, one that it does not list is not gone.
  was_listed: AtomicBool,
  keeps_chat: Mutex<Option<Arc<()>>>,
  goes_with_its_chat: OnceLock<Effect>,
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
  pub page: Option<Arc<dyn Page>>,
  /// In a tab one page can come in place of another.
  pub page_number: u64,
  pub is_refused: bool,
  pub not_started: Option<Url>,
  is_left_behind: bool,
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
    is_same
      && (self.number, self.is_refused, &self.not_started) == (other.number, other.is_refused, &other.not_started)
      && self.is_left_behind == other.is_left_behind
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
      is_left_behind: false,
      whose: Whose::Yours,
      _closes: None,
    }
  }

  pub fn left_behind(&self) -> Option<String> {
    match &self.whose {
      Whose::OfProject(own) if self.is_left_behind => Some(own.clone()),
      _ => None,
    }
  }

  fn is_of_another_than(&self, project: &str) -> bool {
    self.page.is_some() && matches!(&self.whose, Whose::OfProject(own) if own != project)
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
      keyboard: Keyboard::default(),
      open: Truth::new(open, |open| (open.tabs.clone(), open.front), show),
      was_listed: AtomicBool::new(chat.listed.with_untracked(Option::is_some)),
      keeps_chat: Mutex::default(),
      goes_with_its_chat: OnceLock::new(),
    }
  }

  pub fn tabs(&self) -> &Signal<Arc<[Tab]>> {
    &self.tabs
  }

  /// As long as there is no tab, the number that the first one gets.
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
    let look_like_the_window = {
      let (web, settings) = (pages.0.web.clone(), known.settings().clone());
      Effect::new(move || web.tells_the_theme(settings.with(|settings| settings.general.theme)))
    };
    lock(&pages.0.rules).extend([go_with_their_chat, look_like_the_window]);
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
    drop(of_chats);
    own.goes_with_its_chat.get_or_init(|| self.go_into_the_project_of(&own));
    own
  }

  fn known_of(&self, chat: &OpenChat) -> Option<Arc<OfChat>> {
    lock(&self.0.of_chats).get(&chat.identity).cloned()
  }

  pub fn keyboard_goes_on_in(&self, chat: &OpenChat) {
    if let Some(own) = self.known_of(chat) {
      own.keyboard.goes_on_in_the_chat();
    }
  }

  fn go_into_the_project_of(&self, own: &Arc<OfChat>) -> Effect {
    let (pages, project, own) = (Arc::downgrade(&self.0), own.project.clone(), Arc::downgrade(own));
    Effect::new(move || {
      // It is known only once the runner has told of the chat.
      let Some(project) = project.get() else { return };
      let (Some(pages), Some(own)) = (pages.upgrade(), own.upgrade()) else {
        return;
      };
      let of_another = own.open.change(|open| {
        open.tabs.iter_mut().for_each(|tab| tab.is_left_behind = false);
        let of_another = open.tabs.iter().filter(|tab| tab.is_of_another_than(&project));
        of_another.map(|tab| tab.number).collect::<Vec<_>>()
      });
      for number in of_another {
        let goes = goes_into_the_project(Arc::downgrade(&pages), Arc::downgrade(&own), number);
        pages.runtime.spawn(goes);
      }
    })
  }

  pub fn can_be_shown(&self) -> bool {
    self.0.web.is_installed()
  }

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

  pub fn show(&self, chat: &OpenChat) {
    let own = self.of(chat);
    if !own.has_page() {
      own.keyboard.leads_to_the_address();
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
    own.keyboard.leads_to_the_address();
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
      own.open.change(|open| {
        open.front = tab.number;
        open.put(tab, None);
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

  pub fn decides_what_becomes_of(&self, chat: &OpenChat, number: u64, is_closed: bool) {
    if is_closed {
      self.close(chat, number);
      return;
    }
    self.of(chat).open.change(|open| {
      for tab in open.tabs.iter_mut().filter(|tab| tab.number == number) {
        tab.is_left_behind = false;
      }
    });
  }

  /// Says whether they had it. What a page has open is closed with the press, or the next one would take the keyboard back.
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
    true
  }

  pub fn gives_up_what_was_refused(&self, chat: &OpenChat, number: u64) {
    self.of(chat).open.change(|open| {
      for tab in open.tabs.iter_mut().filter(|tab| tab.number == number) {
        tab.is_refused = false;
      }
    });
  }

  fn go_anew(&self, own: &Arc<OfChat>, number: u64, address: &Url, behind: Option<u64>) {
    let whose = Whose::of(address, own.project.get_untracked());
    let tab = self.tab_at(own, number, address, whose);
    let before = own.open.change(|open| {
      let before = open.tabs.iter().find(|tab| tab.number == number).cloned();
      open.front = number;
      open.put(tab, behind);
      before
    });
    drop(before);
  }

  /// Also one at a site that a link has led to stays a page of the project.
  fn go_into_the_project(&self, own: &Arc<OfChat>, number: u64, address: &Url) {
    let whose = Whose::OfProject(own.project.get_untracked().unwrap_or_default());
    let tab = self.tab_at(own, number, address, whose);
    let before = own.open.change(|open| {
      let before = open.tabs.iter_mut().find(|own| own.number == number)?;
      Some(std::mem::replace(before, tab))
    });
    drop(before);
  }

  fn tab_at(&self, own: &Arc<OfChat>, number: u64, address: &Url, whose: Whose) -> Tab {
    let on_window = self.takes_windows(own, &whose);
    let page = self.0.web.open(address, &whose, &on_window);
    let empty = Tab::new(number);
    Tab {
      not_started: page.is_none().then(|| address.clone()),
      _closes: page
        .as_ref()
        .map(|page| self.closes_by_itself(own, empty.page_number, &**page)),
      page,
      whose,
      ..empty
    }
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

fn keeps(own: &OfChat, chat: &OpenChat) {
  lock(&own.keeps_chat).get_or_insert_with(|| chat.keep_open());
}

async fn goes_into_the_project(pages: Weak<Inner>, own: Weak<OfChat>, number: u64) {
  let page = own.upgrade().and_then(|own| own.tab(number)?.page);
  let Some(page) = page else { return };
  let is_written_in = page.is_written_in().await;
  let (Some(pages), Some(own)) = (pages.upgrade().map(Pages), own.upgrade()) else {
    return;
  };
  let project = own.project.get_untracked().unwrap_or_default();
  // It can have gone meanwhile, or the chat is back in its project.
  let Some(tab) = own.tab(number).filter(|tab| tab.is_of_another_than(&project)) else {
    return;
  };
  let is_it = |own: &Arc<dyn Page>| Arc::ptr_eq(own, &page);
  let address = Url::parse(&page.address().get_untracked()).ok();
  match address {
    _ if !tab.page.as_ref().is_some_and(is_it) => {}
    Some(address) if !is_written_in => pages.go_into_the_project(&own, number, &address),
    _ => own.open.change(|open| {
      for tab in open.tabs.iter_mut().filter(|tab| tab.number == number) {
        tab.is_left_behind = true;
      }
    }),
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
