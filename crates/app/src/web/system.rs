mod commands;
mod heard;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use lurq::core::{Effect, Signal};
use lurq::node::Element;
use lurq_browser::{
  Area, Browser as Engine, Cookie, EngineOptions, JournalOptions, Listening, OnRequest, PageOptions, Profile,
  ProfileData, Reply, Request, Right, Rules, SignIn, Site, Sites, WebPage, WebView,
};
use serde_json::json;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;
use tokio::runtime::Handle;
use url::Url;

use self::heard::Heard;
use crate::known::lock;
use crate::web::rules::{Whose, may_go_to, may_open};
use crate::web::{OnWindow, Page, Stands, Web};

const WITHOUT_PAGES: Duration = Duration::from_secs(5 * 60);
/// Of the addresses that the browser tells while it loads, each is looked at as it comes, and none is kept.
const LONGEST_ADDRESS: usize = 4096;

/// It runs while there are pages, and a while longer.
pub struct Browser(Arc<Inner>);

struct Inner {
  folder: PathBuf,
  clock: Clock,
  words: Words,
  runtime: Handle,
  running: Mutex<Running>,
  /// What a person has said is to be remembered for a site, by the profile. It ends with the window.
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
  fn open(&self, address: &Url, whose: &Whose, on_window: &OnWindow) -> Option<Arc<dyn Page>> {
    let page = self.0.page(address.as_str(), whose, on_window)?;
    page.page.go(address.as_str());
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
    let heard = Arc::new(Heard::going_to(address));
    let options = PageOptions {
      profile: Profile::kept(whose.profile()),
      on_request: self.answers(&heard, whose, on_window),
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
    let follows = [follows_address(&page, &heard), follows_loading(&page, &heard)];
    Some(Arc::new(Shown {
      page,
      heard,
      runtime: self.runtime.clone(),
      rules: self.rules(whose),
      _listening: listening,
      _follows: follows,
      _counted: Counted(Arc::downgrade(self)),
    }))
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
  fn answers(self: &Arc<Self>, heard: &Arc<Heard>, whose: &Whose, on_window: &OnWindow) -> OnRequest {
    let (inner, heard) = (Arc::downgrade(self), heard.clone());
    let (whose, on_window, rules) = (whose.clone(), on_window.clone(), self.rules(whose));
    Arc::new(move |request| match request {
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
        let page = inner.page(&address, &whose, &on_window)?;
        if on_window(page.clone()) {
          reply.give((&page.page).into());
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
        .settle(&site, Right::Permission(what), reply)
        .map(Request::Question),
      Request::Menu { of, items, reply } => {
        let items = commands::ours(&inner.upgrade()?.words, items);
        Some(Request::Menu { of, items, reply })
      }
      other => Some(other),
    })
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
    let clock = self.clock.clone();
    self.runtime.spawn(async move {
      clock.after(WITHOUT_PAGES).await;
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

struct Shown {
  page: WebPage,
  heard: Arc<Heard>,
  runtime: Handle,
  rules: Rules,
  _listening: Listening,
  _follows: [Effect; 2],
  _counted: Counted,
}

impl Page for Shown {
  fn address(&self) -> &Signal<String> {
    &self.heard.address
  }

  fn title(&self) -> &Signal<String> {
    self.page.title()
  }

  fn loads(&self) -> &Signal<bool> {
    &self.heard.loads
  }

  fn can_go_back(&self) -> &Signal<bool> {
    self.page.can_go_back()
  }

  fn can_go_forward(&self) -> &Signal<bool> {
    self.page.can_go_forward()
  }

  fn stands(&self) -> &Signal<Stands> {
    &self.heard.stands
  }

  fn wants_to_close(&self) -> &Signal<bool> {
    self.page.close_wanted()
  }

  fn go(&self, address: &Url) {
    self.heard.is_sent(Some(address.as_str()));
    self.page.go(address.as_str());
  }

  fn back(&self) {
    self.heard.is_sent(None);
    self.page.back();
  }

  fn forward(&self) {
    self.heard.is_sent(None);
    self.page.forward();
  }

  fn load_again(&self) {
    match self.heard.missing_address() {
      // Loaded again as it was, a form would be sent once more, and nobody knows whether it has come the first time.
      Some(address) => {
        self.heard.is_sent(Some(&address));
        self.page.go(&address);
      }
      None => self.page.reload(),
    }
  }

  fn tries_again(&self) {
    if let Some(address) = self.heard.missing_address()
      && self.heard.is_sent_quietly()
    {
      self.page.go(&address);
    }
  }

  fn stop(&self) {
    self.page.stop();
  }

  fn leaves_full_screen(&self) -> bool {
    let is_full = self.page.full_screen().get_untracked();
    if is_full {
      drop(self.page.eval("document.exitFullscreen()"));
    }
    is_full
  }

  fn sign_out(&self) {
    let Ok(site) = Site::of(&self.heard.address.get_untracked()) else {
      return;
    };
    let here = Sites::Site(site.clone());
    for rule in self.rules.list().iter().filter(|rule| rule.sites == here) {
      self.rules.forget(&rule.sites, &rule.right);
    }
    let page = self.page.clone();
    self.runtime.spawn(async move {
      forget_cookies(page.data(), &site).await;
      let of_site = json!({ "origin": site.as_str(), "storageTypes": "all" });
      let _ = page.cdp("Storage.clearDataForOrigin", of_site).await;
      if let Ok(items) = page.storage(Area::Page).await {
        let _ = page
          .change_storage(Area::Page, items.into_keys().map(|name| (name, None)))
          .await;
      }
      page.reload();
    });
  }

  fn view(&self) -> Element {
    let view = WebView::new(&self.page).captures_keys(false).shows_agent(false);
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
