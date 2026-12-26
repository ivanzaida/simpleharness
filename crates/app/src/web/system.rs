mod asks;
pub mod commands;
mod complaints;
mod heard;
mod inside;
mod installed;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use lurq::core::{Effect, Signal};
use lurq::node::Element;
use lurq_browser::{
  Area, Browser as Engine, Cookie, Data, EngineOptions, Error, JournalOptions, Life, Listening, OnRequest, PageOptions,
  Part, Profile, ProfileData, Reply, Request, Right, Rules, SignIn, Site, Sites, WebPage, WebView, What as Happens,
};
use serde_json::{Value, json};
use simpleharness_link::pages::Refused;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;
use tokio::runtime::Handle;
use url::Url;

use self::asks::Asks;
use self::heard::{Heard, without_place};
use self::inside::{Inside, hears_what_is_typed};
use crate::known::lock;
use crate::web::agent::hands::Hands;
use crate::web::agent::words;
use crate::web::rules::{Whose, may_go_to, may_open};
use crate::web::{Act, Aim, NotDone, OnWindow, Page, Read, Reading, Spot, Stands, Web, Working};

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
  of_agents: OfAgents,
}

/// With the last page of a profile the browser keeps an empty one for it until it ends itself. So a name is taken again once
/// nothing is left of what was there.
#[derive(Default)]
struct OfAgents {
  names: HashMap<Whose, Named>,
  free: Vec<String>,
}

struct Named {
  name: String,
  pages: usize,
  /// Who a site of HTTP knows by it the browser keeps until it ends, whatever else is cleared.
  has_signed_in_by_http: bool,
}

impl OfAgents {
  fn opens(&mut self, whose: &Whose) -> String {
    let free = &mut self.free;
    let named = self.names.entry(whose.clone()).or_insert_with(|| Named {
      name: free.pop().unwrap_or_else(|| whose.profile()),
      pages: 0,
      has_signed_in_by_http: false,
    });
    named.pages += 1;
    named.name.clone()
  }

  fn signs_in_by_http(&mut self, whose: &Whose) {
    if let Some(named) = self.names.get_mut(whose) {
      named.has_signed_in_by_http = true;
    }
  }

  fn closes_the_last(&mut self, whose: &Whose) -> Option<Named> {
    let named = self.names.get_mut(whose)?;
    named.pages -= 1;
    match named.pages {
      0 => self.names.remove(whose),
      _ => None,
    }
  }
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
    let hands = Hands::new(self.clock.clone(), self.runtime.clone(), whose.begins());
    let (heard, asks) = (Arc::new(Heard::going_to(address, &hands)), Arc::default());
    let profile = match whose.is_kept() {
      true => Profile::kept(whose.profile()),
      false => Profile::temporary(lock(&self.running).of_agents.opens(whose)),
    };
    let options = PageOptions {
      profile: profile.clone(),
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
    let inside = Inside::new(&page, &hands, self.runtime.clone());
    let listening = page.journal().listen({
      let (heard, own) = (heard.clone(), own.clone());
      move |entry| {
        heard.has_failed(&entry.what);
        if let Happens::Crashed(crash) = &entry.what
          && crash.of == Part::Browser
          && let Some(own) = own.upgrade()
        {
          own.inside.watches_from_the_start();
          if own.hands().is_shared() {
            complaints::begins(&own.led.page);
          }
        }
      }
    });
    for event in ["Page.frameNavigated", "Page.frameAttached"] {
      let (heard, own) = (heard.clone(), own.clone());
      page.on_cdp(event, move |said| {
        if said["frame"].is_object() {
          heard.arrives(&said);
        }
        let frame = said["frame"]["id"].as_str().or(said["frameId"].as_str());
        if let (Some(frame), Some(own)) = (frame, own.upgrade()) {
          hears_what_is_typed(&own.led.page, frame);
        }
      });
    }
    let follows = [
      follows_address(&page, &heard),
      follows_loading(&page, &heard),
      follows_life(&page, &heard),
      complaints::are_heard(&page, &hands),
    ];
    Shown {
      inside,
      led: Led { page, heard },
      asks,
      runtime: self.runtime.clone(),
      rules: self.rules(whose),
      _listening: listening,
      _follows: follows,
      _counted: Counted {
        inner: Arc::downgrade(self),
        whose: whose.clone(),
        data: engine.data(&profile),
      },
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
    let hands = heard.hands().clone();
    let answer = move |request| match request {
      // With a program it asks this first, and never for the program itself.
      Request::Navigate { address, .. } if !may_go_to(&address) => {
        if hands.is_acting() {
          goes_nowhere(&hands, &address);
        }
        None
      }
      Request::Navigate { address, reply } => {
        if hands.may_go_to(&address) {
          heard.goes_to(&address);
          reply.allow();
        }
        None
      }
      Request::SignIn { .. } if hands.is_acting() => {
        heard.asks_who_it_is();
        drop(request);
        heard.is_told_who_it_is();
        hands.complains(words::ASKS_WHO_IT_IS);
        None
      }
      request if hands.is_acting() => {
        refused(&hands, &request);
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
        let (heard, inner, whose) = (heard.clone(), inner.clone(), whose.clone());
        let reply = Reply::new(move |given: Option<SignIn>| {
          heard.is_told_who_it_is();
          match given {
            Some(given) => {
              if let Some(inner) = inner.upgrade() {
                lock(&inner.running).of_agents.signs_in_by_http(&whose);
              }
              reply.give(given);
            }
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

  /// Of an agent's page nothing is to be left, and its name is for another one only then.
  fn ends_with_its_page(self: &Arc<Self>, whose: &Whose, data: &ProfileData) {
    let last = lock(&self.running).of_agents.closes_the_last(whose);
    let Some(Named {
      name,
      has_signed_in_by_http,
      ..
    }) = last
    else {
      return;
    };
    lock(&self.allowed).remove(&whose.profile());
    let own = Arc::downgrade(self);
    data.clear(&[Data::All], None).then(move |cleared| {
      if cleared.is_ok()
        && !has_signed_in_by_http
        && let Some(own) = own.upgrade()
      {
        lock(&own.running).of_agents.free.push(name);
      }
    });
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

struct Counted {
  inner: Weak<Inner>,
  whose: Whose,
  data: ProfileData,
}

impl Drop for Counted {
  fn drop(&mut self) {
    if let Some(inner) = self.inner.upgrade() {
      if !self.whose.is_kept() {
        inner.ends_with_its_page(&self.whose, &self.data);
      }
      inner.has_one_page_less();
    }
  }
}

fn goes_nowhere(hands: &Hands, address: &str) {
  const OF_THE_BROWSER: [&str; 6] = ["about", "blob", "data", "file", "javascript", "view-source"];
  match Url::parse(address) {
    Ok(url) if !OF_THE_BROWSER.contains(&url.scheme()) => hands.refuses(Refused::Program(url)),
    _ => hands.complains(words::GOES_NOWHERE),
  }
}

/// What an agent has set off is not for the person to answer, who did not ask for it.
fn refused(hands: &Hands, request: &Request) {
  let url = |address: &str| Url::parse(address).unwrap_or_else(|_| Url::parse("about:blank").expect("it is one"));
  hands.refuses(match request {
    Request::Dialog { text, .. } => Refused::Dialog(text.clone()),
    Request::Files { .. } => Refused::File,
    Request::Window { address, .. } => Refused::Window(url(address)),
    Request::Download { address, .. } => Refused::Download(url(address)),
    Request::OutsideApp { address, .. } => Refused::Program(url(address)),
    Request::Permission { .. } => return hands.complains(words::ONLY_THE_USER_ALLOWS),
    _ => return,
  });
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
  inside: Inside,
  led: Led,
  asks: Arc<Asks>,
  runtime: Handle,
  rules: Rules,
  _listening: Listening,
  _follows: [Effect; 4],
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

  fn hands(&self) -> &Arc<Hands> {
    self.led.heard.hands()
  }

  fn finds(&self, aim: Aim) -> Working<Spot> {
    Box::pin(self.inside.clone().finds(aim))
  }

  fn does(&self, act: Act) -> Working<()> {
    match act {
      Act::Key { keys, .. } if loads_again(&keys) => {
        let (inside, led) = (self.inside.clone(), self.led.clone());
        Box::pin(async move {
          if !led.heard.hands().is_acting() {
            return Err(NotDone::ByPerson);
          }
          inside.begins();
          led.loads_again();
          // It goes only once the browser has said how it came here. This is answered after that.
          let _ = led.page.cdp("Page.getNavigationHistory", json!({})).await;
          Ok(())
        })
      }
      act => Box::pin(self.inside.clone().does(act)),
    }
  }

  fn reads(&self, what: Reading) -> Working<Read> {
    Box::pin(self.inside.clone().reads(what))
  }

  fn comes_to_rest(&self) -> Working<()> {
    Box::pin(self.inside.clone().comes_to_rest())
  }
}

/// The browser is told of keys only what a page may know, and would send a form once more.
fn loads_again(keys: &str) -> bool {
  matches!(
    &*keys.to_ascii_lowercase(),
    "f5" | "control+f5" | "shift+f5" | "control+r" | "controlormeta+r" | "control+shift+r" | "shift+control+r"
  )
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

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn browser_profile_of_an_agent_with_a_sign_in_of_http_is_for_nobody_else() {
    let mut of_agents = OfAgents::default();
    let (one, other) = (Whose::an_agents(), Whose::an_agents());
    let name = of_agents.opens(&one);
    assert_eq!(of_agents.opens(&one), name, "a tab that this page has opened");
    of_agents.signs_in_by_http(&one);
    // The tab in which they have signed in is closed first.
    assert!(of_agents.closes_the_last(&one).is_none());
    let last = of_agents.closes_the_last(&one).unwrap();
    assert!(last.has_signed_in_by_http);
    assert_ne!(of_agents.opens(&other), name);
    assert!(!of_agents.closes_the_last(&other).unwrap().has_signed_in_by_http);
  }
}
