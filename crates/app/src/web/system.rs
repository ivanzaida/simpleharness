pub mod asks;
pub mod commands;
mod heard;
#[cfg_attr(target_os = "macos", path = "system/installed/mac.rs")]
mod installed;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use futures_util::future::BoxFuture;
use lurq::core::{Effect, Signal};
use lurq::node::Element;
use lurq_browser::{
  Area, Browser as Engine, Cookie, EngineOptions, Error, JournalOptions, Life, Listening, OnRequest, PageOptions, Part,
  Pending, Profile, ProfileData, Reply, Request, Rules, SignIn, Site, Sites, WebPage, WebView, What,
};
use serde_json::{Value, json};
use simpleharness_link::settings::Theme;
use simpleharness_ui::browser::{Chosen, Given};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::signals::set;
use tokio::runtime::Handle;
use tokio::time::timeout;
use url::Url;

use self::asks::Asking;
use self::heard::{Heard, Way, without_place};
use crate::known::lock;
use crate::web::rules::{Whose, may_go_to, may_open};
use crate::web::{Asked, OnWindow, Opened, Page, Saved, Stands, Web};

const WITHOUT_PAGES: Duration = Duration::from_secs(5 * 60);
/// Of the addresses that the browser tells while it loads, each is looked at as it comes, and none is kept.
const LONGEST_ADDRESS: usize = 4096;
/// A page that says nothing for so long can have something in it that nobody wants to lose.
const PATIENCE: Duration = Duration::from_secs(1);

const HAS_FOCUS: &str = "document.hasFocus()";
/// Once Tab has led out of a page at one of its ends, WebView2 leads the focus to the other one a moment later.
const IS_LEFT: &str = include_str!("system/scripts/is_left.js");
const HAS_NO_STOP: &str = include_str!("system/scripts/has_no_stop.js");
const IS_SEEN: &str = include_str!("system/scripts/is_seen.js");
const IS_WRITTEN_IN: &str = include_str!("system/scripts/is_written_in.js");
const INITIAL_VALUES: &str = include_str!("system/scripts/initial_values.js");

pub struct Browser(Arc<Inner>);

struct Inner {
  folder: PathBuf,
  clock: Clock,
  words: Words,
  runtime: Handle,
  running: Mutex<Running>,
  /// By the profile. It ends with the window.
  allowed: Mutex<HashMap<String, Rules>>,
  theme: Signal<Theme>,
}

#[derive(Default)]
struct Running {
  engine: Option<Engine>,
  pages: usize,
  opened: u64,
  is_over: bool,
}

impl Browser {
  pub fn new(folder: PathBuf, clock: Clock, words: Words, runtime: Handle) -> Self {
    Self(Arc::new(Inner {
      folder,
      clock,
      words,
      runtime,
      running: Mutex::default(),
      allowed: Mutex::default(),
      theme: Signal::new(Theme::default()),
    }))
  }

  pub fn is_running(&self) -> bool {
    lock(&self.0.running).engine.is_some()
  }
}

impl Web for Browser {
  fn is_installed(&self) -> bool {
    installed::is_webview2_there()
  }

  fn open(&self, address: &Url, whose: &Whose, on_window: &OnWindow) -> Option<Arc<dyn Page>> {
    let page = self.0.page(address.as_str(), whose, on_window)?;
    page.led.page.go(address.as_str());
    Some(page)
  }

  fn tells_the_theme(&self, theme: Theme) {
    set(&self.0.theme, theme);
  }

  fn ends(&self) {
    let engine = {
      let mut running = lock(&self.0.running);
      running.is_over = true;
      running.engine.take()
    };
    drop(engine);
  }
}

impl Inner {
  /// It goes nowhere yet, so that nothing is missed of how it gets there.
  fn page(self: &Arc<Self>, address: &str, whose: &Whose, on_window: &OnWindow) -> Option<Arc<Shown>> {
    let engine = self.engine()?;
    Some(Arc::new_cyclic(|own| {
      self.shown(&engine, own, address, whose, on_window)
    }))
  }

  fn shown(
    self: &Arc<Self>,
    engine: &Engine,
    own: &Weak<Shown>,
    address: &str,
    whose: &Whose,
    on_window: &OnWindow,
  ) -> Shown {
    let heard = Arc::new(Heard::going_to(address));
    let asks = Arc::new(Asking::new(self.rules(whose)));
    let options = PageOptions {
      profile: Profile::kept(whose.profile()),
      on_request: self.answers(own, &heard, &asks, whose, on_window),
      start_scripts: vec![INITIAL_VALUES.to_owned()],
      journal: JournalOptions {
        network: true,
        keeps: 1,
        longest: LONGEST_ADDRESS,
        ..JournalOptions::default()
      },
      ..PageOptions::default()
    };
    let page = engine.blank(options);
    let listening = page.journal().listen({
      let (heard, asks) = (heard.clone(), asks.clone());
      move |entry| match &entry.what {
        // Of a page that it loads again by itself after a fall, lurq_browser says it nowhere else.
        What::Crashed(crash) if crash.of != Part::Frame => asks.is_over(),
        what => heard.has_failed(what),
      }
    });
    page.on_cdp("Page.frameNavigated", {
      let (heard, asks, own) = (heard.clone(), asks.clone(), own.clone());
      move |said| {
        if heard.arrives(&said) {
          asks.is_another_page();
          // The browser can have fallen, and then the page is made anew and knows none of it.
          if let Some(page) = own.upgrade() {
            page.is_typed_in.store(false, Ordering::Relaxed);
            tell_the_theme(&page.led.page, page.theme.get_untracked());
            page.tells_of_the_keyboard();
          }
        } else if heard.has_moved_there(&said) {
          asks.has_come_or_stays();
        }
      }
    });
    page.on_cdp("Page.navigatedWithinDocument", {
      let (heard, asks) = (heard.clone(), asks.clone());
      move |said| {
        if heard.has_moved_there(&said) {
          asks.has_come_or_stays();
        }
      }
    });
    let follows = [
      follows_address(&page, &heard),
      follows_loading(&page, &heard, &asks),
      follows_life(&page, &heard, &asks),
      follows_theme(&page, &self.theme),
    ];
    // lurq_browser tells each page that the keyboard is with it.
    tell_of_the_keyboard(&page, false);
    Shown {
      led: Led { page, heard, asks },
      own: own.clone(),
      theme: self.theme.clone(),
      is_typed_in: AtomicBool::new(false),
      is_watched: AtomicBool::new(false),
      leaves: Mutex::default(),
      runtime: self.runtime.clone(),
      _listening: listening,
      _follows: follows,
      _counted: Counted(Arc::downgrade(self)),
    }
  }

  fn engine(self: &Arc<Self>) -> Option<Engine> {
    let mut running = lock(&self.running);
    if running.is_over {
      return None;
    }
    if running.engine.is_none() {
      // Every window has to ask for the same, or WebView2 lets only the first one into the folder.
      let options = EngineOptions {
        folder: self.folder.clone(),
        ..EngineOptions::default()
      };
      match Engine::start(options) {
        Ok(engine) => running.engine = Some(engine),
        Err(error) => {
          tracing::warn!("the browser cannot be started: {error}");
          return None;
        }
      }
    }
    running.pages += 1;
    running.opened += 1;
    running.engine.clone()
  }

  /// On the browser's thread, which must not wait. It may hold neither the browser nor a page: neither would ever end.
  fn answers(
    self: &Arc<Self>,
    page: &Weak<Shown>,
    heard: &Arc<Heard>,
    asks: &Arc<Asking>,
    whose: &Whose,
    on_window: &OnWindow,
  ) -> OnRequest {
    let (inner, page, heard, asks) = (Arc::downgrade(self), page.clone(), heard.clone(), asks.clone());
    let (whose, on_window) = (whose.clone(), on_window.clone());
    let answer = move |request| match request {
      Request::Navigate { address, reply } => {
        if may_go_to(&address) {
          heard.goes_to(&address);
          reply.allow();
        }
        None
      }
      Request::Window {
        address,
        by_person,
        reply,
        ..
      } => {
        let inner = inner.upgrade().filter(|_| by_person && may_open(&address))?;
        // Until it is there, the page that opens it can write in it, so nothing says where it goes.
        let page = inner.page("", &whose, &on_window)?;
        if on_window(page.clone()) {
          reply.give((&page.led.page).into());
        }
        None
      }
      Request::OutsideApp { .. } => None,
      Request::SignIn { address, realm, reply } => {
        heard.asks_who_it_is();
        let heard = heard.clone();
        let reply = Reply::new(move |given: Option<SignIn>| {
          heard.is_told_who_it_is();
          match given {
            Some(given) => reply.give(given),
            None => reply.refuse(),
          }
        });
        asks.takes(Request::SignIn { address, realm, reply }, None)
      }
      Request::Menu { of, items, reply } => {
        let items = commands::ours(&inner.upgrade()?.words, items);
        let shown = page.upgrade()?;
        let (page, own) = (page.clone(), page.clone());
        let reply = commands::with_our_reload(&items, reply, move || {
          if let Some(page) = page.upgrade() {
            page.load_again();
          }
        });
        let that_write = commands::that_write(&items);
        let reply = once_given(reply, move |command| {
          if let Some(page) = own.upgrade().filter(|_| that_write.contains(command)) {
            page.hears_typing();
          }
        });
        asks.takes(Request::Menu { of, items, reply }, Some(&shown.led.page))
      }
      Request::Files {
        address,
        accepts,
        many,
        folder,
        reply,
      } => {
        let own = page.clone();
        let reply = once_given(reply, move |_| {
          if let Some(page) = own.upgrade() {
            page.hears_typing();
          }
        });
        let page = page.upgrade();
        let files = Request::Files {
          address,
          accepts,
          many,
          folder,
          reply,
        };
        asks.takes(files, page.as_ref().map(|page| &page.led.page))
      }
      other => {
        let page = page.upgrade();
        asks.takes(other, page.as_ref().map(|page| &page.led.page))
      }
    };
    Arc::new(answer)
  }

  fn rules(&self, whose: &Whose) -> Rules {
    lock(&self.allowed).entry(whose.profile()).or_default().clone()
  }

  fn has_one_page_less(self: &Arc<Self>) {
    let opened = {
      let mut running = lock(&self.running);
      running.pages -= 1;
      if running.pages > 0 {
        return;
      }
      running.opened
    };
    let own = Arc::downgrade(self);
    let without_pages = self.clock.after(WITHOUT_PAGES);
    self.runtime.spawn(async move {
      without_pages.await;
      let Some(own) = own.upgrade() else { return };
      let engine = {
        let mut running = lock(&own.running);
        let is_unused = running.pages == 0 && running.opened == opened;
        if is_unused { running.engine.take() } else { None }
      };
      // It waits for the thread of the browser.
      own.runtime.spawn_blocking(move || drop(engine));
    });
  }
}

fn once_given<T: Send + 'static>(reply: Reply<T>, tells: impl FnOnce(&T) + Send + 'static) -> Reply<T> {
  Reply::new(move |given: Option<T>| match given {
    Some(given) => {
      tells(&given);
      reply.give(given);
    }
    None => reply.refuse(),
  })
}

struct Counted(Weak<Inner>);

impl Drop for Counted {
  fn drop(&mut self) {
    if let Some(inner) = self.0.upgrade() {
      inner.has_one_page_less();
    }
  }
}

fn follows_address(page: &WebPage, heard: &Arc<Heard>) -> Effect {
  let (address, heard) = (page.address().clone(), heard.clone());
  Effect::new(move || heard.is_at(&address.get()))
}

fn follows_loading(page: &WebPage, heard: &Arc<Heard>, asks: &Arc<Asking>) -> Effect {
  let (loading, heard, asks) = (page.loading().clone(), heard.clone(), asks.clone());
  Effect::new(move || {
    // Only now: one that asks again and again does so until the next page has come.
    if heard.loads_now(loading.get()) {
      asks.has_come_or_stays();
    }
  })
}

fn follows_life(page: &WebPage, heard: &Arc<Heard>, asks: &Arc<Asking>) -> Effect {
  let (life, heard, asks) = (page.life().clone(), heard.clone(), asks.clone());
  Effect::new(move || {
    let life = life.get();
    heard.is_stuck(life == Life::Stuck);
    if matches!(life, Life::Failed(_)) {
      asks.is_over();
      heard.has_no_browser();
    }
  })
}

fn follows_theme(page: &WebPage, theme: &Signal<Theme>) -> Effect {
  let (page, theme) = (page.clone(), theme.clone());
  Effect::new(move || tell_the_theme(&page, theme.get()))
}

fn tell_the_theme(page: &WebPage, theme: Theme) {
  let value = match theme {
    Theme::Dark => "dark",
    Theme::Light => "light",
  };
  let features = json!([{ "name": "prefers-color-scheme", "value": value }]);
  drop(page.cdp("Emulation.setEmulatedMedia", json!({ "features": features })));
}

fn tell_of_the_keyboard(page: &WebPage, has: bool) {
  drop(page.cdp("Emulation.setFocusEmulationEnabled", json!({ "enabled": has })));
}

/// Unlike with `WebPage::eval` this is not as good as a press to the page.
fn asked(page: &WebPage, script: &str) -> Pending<Value> {
  let script = json!({ "expression": script, "returnByValue": true, "awaitPromise": true });
  page.cdp("Runtime.evaluate", script)
}

fn is_so(said: &Result<Value, Error>) -> Option<bool> {
  said.as_ref().ok()?["result"]["value"].as_bool()
}

type Leaves = Box<dyn FnOnce() + Send>;

#[derive(Clone)]
struct Led {
  page: WebPage,
  heard: Arc<Heard>,
  asks: Arc<Asking>,
}

impl Led {
  fn goes_to(&self, address: &str) {
    self.goes(Way::To(address.to_owned()), |page| page.go(address));
  }

  fn loads_again(&self) {
    let led = self.clone();
    let history = self.page.cdp("Page.getNavigationHistory", json!({}));
    history.then(move |said| {
      // WebView2 would send the form that has led here once more, and does not ask as a browser does.
      match where_a_form_led(&said.unwrap_or_default()) {
        Some(address) => led.loads_anew(address),
        None => led.goes(Way::Again, WebPage::reload),
      }
    });
  }

  /// To a place in what is there already the browser only moves, and loads nothing.
  fn loads_anew(&self, address: &str) {
    self.goes_to(without_place(address));
  }

  fn goes(&self, way: Way, goes: impl FnOnce(&WebPage)) {
    self.heard.is_sent(way);
    self.asks.is_left();
    goes(&self.page);
    // A browser that does not start for the same reason as before is still in the life that it was in.
    let heard = self.heard.clone();
    self.page.cdp("Page.getNavigationHistory", json!({})).then(move |said| {
      if matches!(said, Err(Error::NoBrowser(_))) {
        heard.has_no_browser();
      }
    });
  }
}

/// Each place in a page that somebody has gone to is an entry of its own, which does not say that a form has led to the page.
fn where_a_form_led(history: &Value) -> Option<&str> {
  let now = history["currentIndex"].as_u64()? as usize;
  let entries = history["entries"].as_array()?.get(..=now)?;
  let address = entries.last()?["url"].as_str()?;
  for entry in entries.iter().rev() {
    let own = entry["url"].as_str()?;
    if without_place(own) != without_place(address) {
      return None;
    }
    if entry["transitionType"] == "form_submit" {
      return Some(address);
    }
    if !own.contains('#') {
      return None;
    }
  }
  None
}

struct Shown {
  led: Led,
  own: Weak<Shown>,
  theme: Signal<Theme>,
  is_typed_in: AtomicBool,
  is_watched: AtomicBool,
  leaves: Mutex<Option<Leaves>>,
  runtime: Handle,
  _listening: Listening,
  _follows: [Effect; 4],
  _counted: Counted,
}

impl Shown {
  fn tells_of_the_keyboard(&self) {
    let has = self.led.asks.keyboard();
    tell_of_the_keyboard(&self.led.page, has);
    if has {
      self.is_watched_at_its_ends();
    }
  }

  fn is_watched_at_its_ends(&self) {
    if self.is_watched.swap(true, Ordering::Relaxed) {
      return;
    }
    let own = self.own.clone();
    asked(&self.led.page, IS_LEFT).then(move |said| {
      let Some(page) = own.upgrade() else { return };
      page.is_watched.store(false, Ordering::Relaxed);
      // Of another page nobody has asked it yet.
      if said.is_ok() {
        page.is_left_by_tab();
        page.tells_of_the_keyboard();
      }
    });
  }

  fn is_left_by_tab(&self) {
    let leaves = lock(&self.leaves).take();
    if let Some(leaves) = leaves {
      leaves();
    }
  }

  fn presses_tab(&self, is_back: bool) -> Pending<Value> {
    let shift = if is_back { 8 } else { 0 };
    let key =
      json!({ "type": "rawKeyDown", "key": "Tab", "code": "Tab", "windowsVirtualKeyCode": 9, "modifiers": shift });
    self.led.page.cdp("Input.dispatchKeyEvent", key)
  }

  /// lurq_browser tells a page that is seen again that the keyboard is with it.
  fn is_seen_again(&self) {
    let own = self.own.clone();
    asked(&self.led.page, IS_SEEN).then(move |_| {
      if let Some(page) = own.upgrade() {
        page.tells_of_the_keyboard();
      }
    });
  }
}

impl Page for Shown {
  fn address(&self) -> &Signal<String> {
    &self.led.heard.address
  }

  fn title(&self) -> &Signal<String> {
    self.led.page.title()
  }

  fn loads(&self) -> &Signal<bool> {
    &self.led.heard.loads
  }

  fn can_go_back(&self) -> &Signal<bool> {
    self.led.page.can_go_back()
  }

  fn can_go_forward(&self) -> &Signal<bool> {
    self.led.page.can_go_forward()
  }

  fn stands(&self) -> &Signal<Stands> {
    &self.led.heard.stands
  }

  fn wants_to_close(&self) -> &Signal<bool> {
    self.led.page.close_wanted()
  }

  fn asks(&self) -> &Signal<Option<Asked>> {
    self.led.asks.asks()
  }

  fn answers(&self, number: u64, given: Given, lasts: bool) {
    if self.led.asks.answers(number, given, lasts) {
      self.led.heard.stays_after_all();
    }
  }

  fn opens(&self) -> &Signal<Option<Opened>> {
    self.led.asks.opens()
  }

  fn chooses(&self, number: u64, chosen: Option<Chosen>) {
    if self.led.asks.chooses(number, chosen) {
      self.hears_typing();
    }
  }

  fn saves(&self) -> &Signal<Option<Saved>> {
    self.led.asks.saves()
  }

  fn allows_to_save(&self, number: u64, may: bool) {
    self.led.asks.allows_to_save(number, may);
  }

  fn has_the_keyboard(&self, has: bool) {
    if self.led.asks.has_the_keyboard(has) {
      self.tells_of_the_keyboard();
    }
  }

  fn tab(&self, is_back: bool, leaves: Leaves) {
    *lock(&self.leaves) = Some(leaves);
    let own = self.own.clone();
    self.presses_tab(is_back).then(move |_| {
      let Some(page) = own.upgrade() else { return };
      // Out of a frame at its end the page itself is not told that it is left.
      asked(&page.led.page, HAS_FOCUS).then(move |said| {
        let Some(page) = own.upgrade() else { return };
        match is_so(&said) {
          Some(false) => page.is_left_by_tab(),
          _ => drop(lock(&page.leaves).take()),
        }
      });
    });
  }

  fn is_come_to_by_tab(&self, is_back: bool) {
    // Without it the key would do nothing there.
    self.has_the_keyboard(true);
    let own = self.own.clone();
    asked(&self.led.page, HAS_NO_STOP).then(move |said| {
      if let Some(page) = own.upgrade().filter(|_| is_so(&said) == Some(true)) {
        drop(page.presses_tab(is_back));
      }
    });
  }

  fn hears_typing(&self) {
    self.is_typed_in.store(true, Ordering::Relaxed);
  }

  fn is_written_in(&self) -> BoxFuture<'static, bool> {
    let is_typed_in = self.is_typed_in.load(Ordering::Relaxed);
    let said = asked(&self.led.page, IS_WRITTEN_IN);
    Box::pin(async move {
      let said = timeout(PATIENCE, said).await;
      is_typed_in || !said.is_ok_and(|said| is_so(&said) == Some(false))
    })
  }

  fn go(&self, address: &Url) {
    let Led { page, heard, .. } = &self.led;
    let is_at = page.address().with_untracked(|own| Url::parse(own));
    let is_there = heard.missing_address().is_none() && is_at.is_ok_and(|own| own == *address);
    // Without a place in the address the browser loads again by itself what is there already.
    match is_there && address.fragment().is_some() {
      true => {
        heard.is_sent(Way::To(address.to_string()));
        self.led.loads_again();
      }
      false => self.led.goes_to(address.as_str()),
    }
  }

  // Where it can go nowhere, the engine does nothing and tells nobody, and what is covered would stay so.
  fn back(&self) {
    if self.can_go_back().get_untracked() {
      self.led.goes(Way::ThroughHistory, WebPage::back);
    }
  }

  fn forward(&self) {
    if self.can_go_forward().get_untracked() {
      self.led.goes(Way::ThroughHistory, WebPage::forward);
    }
  }

  fn load_again(&self) {
    match self.led.heard.missing_address() {
      // Loaded again as it was, a form would be sent once more, and nobody knows whether it has come the first time.
      Some(address) if !address.is_empty() => self.led.goes_to(&address),
      _ => self.led.loads_again(),
    }
  }

  fn tries_again(&self) {
    let Led { page, heard, asks } = &self.led;
    // The engine would refuse to save it any more.
    let has_a_file = asks.saves().with_untracked(Option::is_some);
    if let Some(address) = heard.missing_address()
      && !has_a_file
      && heard.is_sent_quietly()
    {
      page.go(&address);
    }
  }

  fn stop(&self) {
    self.led.page.stop();
  }

  fn leaves_full_screen(&self) -> bool {
    let is_full = self.led.page.full_screen().get_untracked();
    if is_full {
      drop(self.led.page.eval("document.exitFullscreen()"));
    }
    is_full
  }

  fn sign_out(&self) {
    let address = self.led.heard.address.get_untracked();
    let Ok(site) = Site::of(&address) else { return };
    let here = Sites::Site(site.clone());
    let rules = self.led.asks.rules();
    for rule in rules.list().iter().filter(|rule| rule.sites == here) {
      rules.forget(&rule.sites, &rule.right);
    }
    let led = self.led.clone();
    self.runtime.spawn(async move {
      let page = &led.page;
      forget_cookies(page.data(), &site).await;
      let of_site = json!({ "origin": site.as_str(), "storageTypes": "all" });
      let _ = page.cdp("Storage.clearDataForOrigin", of_site).await;
      if let Ok(items) = page.storage(Area::Page).await {
        let _ = page
          .change_storage(Area::Page, items.into_keys().map(|name| (name, None)))
          .await;
      }
      // Loaded again, a page that a form has led to would sign in once more.
      led.loads_anew(&address);
    });
  }

  fn view(&self) -> Element {
    self.is_seen_again();
    let view = WebView::new(&self.led.page).captures_keys(false).shows_agent(false);
    lurq::components::Row::new().size(ALL, ALL).child(view).into()
  }
}

const ALL: lurq::node::dimension::Dimension = lurq::node::dimension::Dimension::Pct(100.0);

/// Also those that are only for another part of the site, which the browser does not name when it is asked for an address.
async fn forget_cookies(data: &ProfileData, site: &Site) {
  let Ok(cookies) = data.cookies(None).await else { return };
  for Cookie { name, domain, path, .. } in cookies.iter().filter(|cookie| is_sent_to(&cookie.domain, site.host())) {
    let _ = data.remove_cookie(name, domain, path).await;
  }
}

fn is_sent_to(domain: &str, host: &str) -> bool {
  match domain.strip_prefix('.') {
    Some(domain) => host == domain || host.strip_suffix(domain).is_some_and(|under| under.ends_with('.')),
    None => host == domain,
  }
}
