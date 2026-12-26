mod asks;
pub mod commands;
mod heard;
mod installed;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use lurq::core::{Effect, Signal};
use lurq::node::Element;
use lurq_browser::{
  Area, Browser as Engine, Cookie, EngineOptions, Error, JournalOptions, Life, Listening, OnRequest, PageOptions,
  Profile, ProfileData, Reply, Request, Right, Rules, SignIn, Site, Sites, WebPage, WebView,
};
use serde_json::{Value, json};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;
use tokio::runtime::Handle;
use url::Url;

use self::asks::Asks;
use self::heard::{Heard, without_place};
use crate::known::lock;
use crate::web::rules::{Whose, may_go_to, may_open};
use crate::web::{OnWindow, Page, Stands, Web};

const WITHOUT_PAGES: Duration = Duration::from_secs(5 * 60);
/// Of the addresses that the browser tells while it loads, each is looked at as it comes, and none is kept.
const LONGEST_ADDRESS: usize = 4096;

pub struct Browser(Arc<Inner>);

struct Inner {
  folder: PathBuf,
  clock: Clock,
  words: Words,
  runtime: Handle,
  running: Mutex<Running>,
  /// By the profile. It ends with the window.
  allowed: Mutex<HashMap<String, Rules>>,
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
    let (heard, asks) = (Arc::new(Heard::going_to(address)), Arc::default());
    let options = PageOptions {
      profile: Profile::kept(whose.profile()),
      on_request: self.answers(own, &heard, &asks, whose, on_window),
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
      let heard = heard.clone();
      move |entry| heard.has_failed(&entry.what)
    });
    page.on_cdp("Page.frameNavigated", {
      let heard = heard.clone();
      move |said| heard.arrives(&said)
    });
    let follows = [
      follows_address(&page, &heard),
      follows_loading(&page, &heard),
      follows_life(&page, &heard),
    ];
    Shown {
      led: Led { page, heard },
      asks,
      runtime: self.runtime.clone(),
      rules: self.rules(whose),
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
    asks: &Arc<Asks>,
    whose: &Whose,
    on_window: &OnWindow,
  ) -> OnRequest {
    let (inner, page, heard, asks) = (Arc::downgrade(self), page.clone(), heard.clone(), asks.clone());
    let (whose, on_window, rules) = (whose.clone(), on_window.clone(), self.rules(whose));
    let own = asks.clone();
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
        Some(Request::SignIn { address, realm, reply })
      }
      // A page can ask again as soon as it is refused. With these there is a box by which it is asked no more.
      Request::Permission { site, what, reply } => rules
        .settle(&site, Right::Permission(what), own.until_answered(reply))
        .map(Request::Question),
      Request::Menu { of, items, reply } => {
        let items = commands::ours(&inner.upgrade()?.words, items);
        let page = page.clone();
        let reply = commands::with_our_reload(&items, reply, move || {
          if let Some(page) = page.upgrade() {
            page.load_again();
          }
        });
        // lurq_browser makes a question without words of a menu or a list in which nothing is.
        (!items.is_empty()).then(|| Request::Menu { of, items, reply })
      }
      Request::List { items, .. } if items.is_empty() => None,
      other => Some(other),
    };
    Arc::new(move |request| answer(request).map(|left| asks.count(left)))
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

fn follows_loading(page: &WebPage, heard: &Arc<Heard>) -> Effect {
  let (loading, heard) = (page.loading().clone(), heard.clone());
  Effect::new(move || heard.loads_now(loading.get()))
}

fn follows_life(page: &WebPage, heard: &Arc<Heard>) -> Effect {
  let (life, heard) = (page.life().clone(), heard.clone());
  Effect::new(move || {
    if matches!(life.get(), Life::Failed(_)) {
      heard.has_no_browser();
    }
  })
}

#[derive(Clone)]
struct Led {
  page: WebPage,
  heard: Arc<Heard>,
}

impl Led {
  fn goes_to(&self, address: &str) {
    self.goes(Some(address), |page| page.go(address));
  }

  fn loads_again(&self) {
    let led = self.clone();
    let history = self.page.cdp("Page.getNavigationHistory", json!({}));
    history.then(move |said| {
      // WebView2 would send the form that has led here once more, and does not ask as a browser does.
      match where_a_form_led(&said.unwrap_or_default()) {
        Some(address) => led.loads_anew(address),
        None => led.goes(None, WebPage::reload),
      }
    });
  }

  /// To a place in what is there already the browser only moves, and loads nothing.
  fn loads_anew(&self, address: &str) {
    self.goes_to(without_place(address));
  }

  fn goes(&self, to: Option<&str>, goes: impl FnOnce(&WebPage)) {
    self.heard.is_sent(to);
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
  asks: Arc<Asks>,
  runtime: Handle,
  rules: Rules,
  _listening: Listening,
  _follows: [Effect; 3],
  _counted: Counted,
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

  fn asks(&self) -> bool {
    self.asks.are_open()
  }

  fn is_stuck(&self) -> bool {
    self.led.page.life().with_untracked(|life| *life == Life::Stuck)
  }

  fn go(&self, address: &Url) {
    let Led { page, heard } = &self.led;
    let is_at = page.address().with_untracked(|own| Url::parse(own));
    let is_there = heard.missing_address().is_none() && is_at.is_ok_and(|own| own == *address);
    // Without a place in the address the browser loads again by itself what is there already.
    match is_there && address.fragment().is_some() {
      true => {
        heard.is_sent(Some(address.as_str()));
        self.led.loads_again();
      }
      false => self.led.goes_to(address.as_str()),
    }
  }

  // Where it can go nowhere, the engine does nothing and tells nobody, and what is covered would stay so.
  fn back(&self) {
    if self.can_go_back().get_untracked() {
      self.led.goes(None, WebPage::back);
    }
  }

  fn forward(&self) {
    if self.can_go_forward().get_untracked() {
      self.led.goes(None, WebPage::forward);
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
    let Led { page, heard } = &self.led;
    if let Some(address) = heard.missing_address()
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
    for rule in self.rules.list().iter().filter(|rule| rule.sites == here) {
      self.rules.forget(&rule.sites, &rule.right);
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
