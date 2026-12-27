pub mod asks;
pub mod commands;
mod engine;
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
  Area, Browser as Engine, Cookie, EngineOptions, JournalOptions, Life, Listening, OnRequest, PageOptions, Part,
  Profile, ProfileData, Reply, Request, Rules, SignIn, Site, Sites, WebPage, WebView, What,
};
use simpleharness_link::settings::Theme;
use simpleharness_ui::browser::{Chosen, Given};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::signals::set;
use tokio::runtime::Handle;
use tokio::time::timeout;
use url::Url;

use self::asks::Asking;
use self::engine::{Arrivals, Hears, Listens};
use self::heard::{Heard, Way, without_place};
use crate::known::lock;
use crate::web::rules::{Whose, may_go_to, may_open};
use crate::web::{Asked, OnWindow, Opened, Page, Saved, Stands, Web};

const WITHOUT_PAGES: Duration = Duration::from_secs(5 * 60);
/// Of the addresses that the browser tells while it loads, each is looked at as it comes, and none is kept.
const LONGEST_ADDRESS: usize = 4096;
/// A page that says nothing for so long can have something in it that nobody wants to lose.
const PATIENCE: Duration = Duration::from_secs(1);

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
    let arrivals = Arc::new(Arrivals::new());
    let mut start_scripts = arrivals.scripts();
    start_scripts.push(INITIAL_VALUES.to_owned());
    let options = PageOptions {
      profile: Profile::kept(whose.profile()),
      on_request: self.answers(own, (&heard, &asks, &arrivals), whose, on_window),
      start_scripts,
      journal: JournalOptions {
        keeps: 1,
        longest: LONGEST_ADDRESS,
        ..engine::journal()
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
    let hears = Hears {
      is_at: Box::new({
        let heard = heard.clone();
        move |address| heard.is_at(address)
      }),
      comes: Box::new({
        let (heard, asks, own) = (heard.clone(), asks.clone(), own.clone());
        move |came| {
          heard.arrives(came);
          asks.is_another_page();
          // The browser can have fallen, and then the page is made anew and knows none of it.
          if let Some(page) = own.upgrade() {
            page.is_typed_in.store(false, Ordering::Relaxed);
            engine::tell_the_theme(&page.led.page, page.theme.get_untracked());
          }
        }
      }),
      moves: Box::new({
        let (heard, asks) = (heard.clone(), asks.clone());
        move |address| {
          if heard.has_moved_there(address) {
            asks.has_come_or_stays();
          }
        }
      }),
    };
    let hears_arrivals = arrivals.listen(&page, hears);
    let follows = [
      follows_loading(&page, &heard, &asks, &arrivals),
      follows_life(&page, &heard, &asks),
      follows_theme(&page, &self.theme),
    ];
    Shown {
      led: Led { page, heard, asks },
      theme: self.theme.clone(),
      is_typed_in: AtomicBool::new(false),
      runtime: self.runtime.clone(),
      _listening: (listening, hears_arrivals),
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
    (heard, asks, arrivals): (&Arc<Heard>, &Arc<Asking>, &Arc<Arrivals>),
    whose: &Whose,
    on_window: &OnWindow,
  ) -> OnRequest {
    let (inner, page, heard, asks) = (Arc::downgrade(self), page.clone(), heard.clone(), asks.clone());
    let (whose, on_window, arrivals) = (whose.clone(), on_window.clone(), arrivals.clone());
    let answer = move |request| match request {
      Request::Navigate { address, reply } => {
        if may_go_to(&address) {
          heard.goes_to(&address);
          arrivals.goes_to(&address);
          asks.goes_somewhere();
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

fn follows_loading(page: &WebPage, heard: &Arc<Heard>, asks: &Arc<Asking>, arrivals: &Arc<Arrivals>) -> Effect {
  let (loading, arrivals) = (page.loading().clone(), arrivals.clone());
  let (heard, asks) = (heard.clone(), asks.clone());
  Effect::new(move || {
    // Only now: one that asks again and again does so until the next page has come.
    let loads = loading.get();
    if !loads {
      arrivals.has_ended();
    }
    if heard.loads_now(loads) {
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
  Effect::new(move || engine::tell_the_theme(&page, theme.get()))
}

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
    engine::no_form_is_sent_again(&self.page, move |instead| match instead {
      Some(address) => led.loads_anew(address),
      None => led.goes(Way::Again, WebPage::reload),
    });
  }

  /// To a place in what is there already the browser only moves, and loads nothing.
  fn loads_anew(&self, address: &str) {
    self.goes_to(without_place(address));
  }

  fn goes(&self, way: Way, goes: impl FnOnce(&WebPage)) {
    let is_a_step = way == Way::ThroughHistory;
    self.heard.is_sent(way);
    self.asks.is_left();
    goes(&self.page);
    if is_a_step {
      let (heard, asks) = (self.heard.clone(), self.asks.clone());
      engine::after_a_step_through_history(&self.page, move || {
        if heard.has_not_begun() {
          asks.has_come_or_stays();
        }
      });
    }
    let heard = self.heard.clone();
    engine::may_not_start(&self.page, move || heard.has_no_browser());
  }
}

struct Shown {
  led: Led,
  theme: Signal<Theme>,
  is_typed_in: AtomicBool,
  runtime: Handle,
  _listening: (Listening, Listens),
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
    self.led.asks.has_the_keyboard(has);
  }

  fn hears_typing(&self) {
    self.is_typed_in.store(true, Ordering::Relaxed);
  }

  fn is_written_in(&self) -> BoxFuture<'static, bool> {
    let is_typed_in = self.is_typed_in.load(Ordering::Relaxed);
    let said = engine::is_so(&self.led.page, IS_WRITTEN_IN);
    Box::pin(async move {
      let said = timeout(PATIENCE, said).await;
      is_typed_in || said.ok().flatten() != Some(false)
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
      engine::forget_site(page, &site).await;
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
    let view = WebView::new(&self.led.page)
      .captures_keys(false)
      .shows_agent(false)
      .shows_stuck(false);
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
