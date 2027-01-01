pub mod asks;
pub mod commands;
mod complaints;
mod engine;
mod heard;
mod inside;
#[cfg_attr(target_os = "macos", path = "system/installed/mac.rs")]
mod installed;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;
use std::{fs, io};

use lurq::core::{Effect, Signal};
use lurq::node::Element;
use lurq_browser::{
  Area, Browser as Engine, Cookie, Data, Dialog, EngineOptions, JournalOptions, Life, Listening, OnRequest,
  PageOptions, Part, Profile, ProfileData, Reply, Request, Rules, SignIn, Site, Sites, WebPage, WebView,
  What as Happens,
};
use serde_json::json;
use simpleharness_link::pages::{Refused, loads_again};
use simpleharness_link::settings::Theme;
use simpleharness_ui::browser::{Chosen, Given};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::keys::IS_A_MAC;
use simpleharness_ui::signals::set;
use tokio::runtime::Handle;
use url::Url;

use self::asks::Asking;
use self::engine::{Arrivals, Hears, Listens};
use self::heard::{Heard, Way, without_place};
use self::inside::{Inside, follows_documents};
use crate::known::lock;
use crate::web::agent::hands::{Because, Hands};
use crate::web::agent::words;
use crate::web::profiles::{Folder, Profiles};
use crate::web::rules::{OF_A_PROJECT, Whose, may_go_to, may_open, profile_of_project};
use crate::web::{
  Act, Aim, Asked, Leaves, NotDone, OnWindow, Opened, Page, Read, Reading, Saved, Spot, Stands, Web, Working,
};

const WITHOUT_PAGES: Duration = Duration::from_secs(5 * 60);
/// Of the addresses that the browser tells while it loads, each is looked at as it comes, and none is kept.
const LONGEST_ADDRESS: usize = 4096;
/// WebView2 makes it in the folder that it is given, and in it `WV2Profile_` and the name for each profile. `lurq_browser` puts the
/// `k-` before the name of one that is kept.
const OF_WEBVIEW2: &str = "EBWebView";
const KEPT: &str = "WV2Profile_k-";

pub struct Browser(Arc<Inner>);

struct Inner {
  profiles: Profiles,
  clock: Clock,
  words: Words,
  runtime: Handle,
  running: Mutex<Running>,
  folder: Arc<Folder>,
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
  of_chats: HashMap<String, InUse>,
}

#[derive(Default)]
struct InUse {
  pages: usize,
  is_to_be_deleted: bool,
}

impl Browser {
  pub fn new(
    folder: impl Fn() -> Option<PathBuf> + Send + Sync + 'static,
    computer: &str,
    clock: Clock,
    words: Words,
    runtime: Handle,
  ) -> Self {
    let folder: Arc<Folder> = Arc::new(Box::new(folder));
    let of_profiles = folder.clone();
    Self(Arc::new(Inner {
      profiles: Profiles::new(move || of_profiles(), computer),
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

  fn lets_agents_in(&self) -> bool {
    true
  }

  fn open(&self, address: &Url, whose: &Whose, on_window: &OnWindow) -> Option<Arc<dyn Page>> {
    let page = self.0.page(address.as_str(), whose, on_window)?;
    page.led.page.go(address.as_str());
    Some(page)
  }

  fn profiles(&self) -> &Profiles {
    &self.0.profiles
  }

  fn deletes(&self, profile: &str) {
    self.0.deletes(profile);
  }

  fn deletes_those_of_projects(&self, folders: Vec<String>) {
    match IS_A_MAC {
      true => {
        let names = folders.iter().map(|folder| profile_of_project(folder));
        self.0.profiles.deletes_those_of_projects(names);
      }
      false => self.0.removes_what_nobody_has(),
    }
  }

  fn tells_the_theme(&self, theme: Theme) {
    set(&self.0.theme, theme);
  }

  fn ends(&self) {
    let engine = {
      let mut running = lock(&self.0.running);
      running.is_over = true;
      running.of_chats.clear();
      running.engine.take()
    };
    drop(engine);
    self.0.profiles.ends();
  }

  fn begins_again(&self) {
    lock(&self.0.running).is_over = false;
    self.0.profiles.begins_again();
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
    let heard = Arc::new(Heard::going_to(address, &hands));
    let asks = Arc::new(Asking::new(self.rules(whose)));
    let arrivals = Arc::new(Arrivals::new());
    let options = PageOptions {
      profile: Profile::kept(whose.profile()),
      on_request: self.answers(own, (&heard, &asks, &arrivals), whose, on_window),
      start_scripts: arrivals.scripts(),
      journal: JournalOptions {
        keeps: 1,
        longest: LONGEST_ADDRESS,
        ..engine::journal()
      },
      ..PageOptions::default()
    };
    if let Whose::OfChat(name) = whose {
      lock(&self.running).of_chats.entry(name.clone()).or_default().pages += 1;
    }
    let page = engine.blank(options);
    let inside = Inside::new(&page, &hands, &arrivals, self.runtime.clone());
    let listening = page.journal().listen({
      let (heard, asks, own) = (heard.clone(), asks.clone(), own.clone());
      move |entry| {
        let Happens::Crashed(crash) = &entry.what else {
          heard.has_failed(&entry.what);
          return;
        };
        // Of a page that it loads again by itself after a fall, lurq_browser says it nowhere else.
        if crash.of != Part::Frame {
          asks.is_over();
          if let Some(page) = own.upgrade() {
            page.inside.has_fallen();
          }
        }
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
            engine::tell_the_theme(&page.led.page, page.theme.get_untracked());
            page.inside.has_another_document();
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
    follows_documents(&page, {
      let own = own.clone();
      move || own.upgrade().map(|page| page.led.page.clone())
    });
    let follows = [
      follows_loading(&page, &heard, &asks, &arrivals),
      follows_life(&page, &heard, &asks),
      follows_theme(&page, &self.theme),
      follows_touches(&page, &hands),
      follows_what_is_made(&page, own),
    ];
    let complaints = complaints::are_heard(&page, &hands);
    Shown {
      inside,
      led: Led { page, heard, asks },
      theme: self.theme.clone(),
      runtime: self.runtime.clone(),
      _listening: (listening, hears_arrivals, complaints),
      _follows: follows,
      _counted: Counted {
        inner: Arc::downgrade(self),
        whose: whose.clone(),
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
        folder: (self.folder)()?,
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
    let hands = heard.hands().clone();
    let answer = move |request| {
      let request = match request {
        // With a program it asks this first, and never for the program itself.
        Request::Navigate { address, .. } if !may_go_to(&address) => {
          if hands.is_acting() {
            goes_nowhere(&hands, &address);
          }
          return None;
        }
        Request::Navigate {
          address,
          by_person,
          reply,
        } => {
          if hands.may_go_to(&address, heard.is_led_by_the_person(by_person)) {
            heard.goes_to(&address);
            arrivals.goes_to(&address);
            asks.goes_somewhere();
            reply.allow();
          } else {
            // Where a step was to lead, it has not even begun, and nothing else says that it is over.
            heard.stays_after_all();
            asks.has_come_or_stays();
          }
          return None;
        }
        // Nobody is asked: the address alone is loaded, whoever has pressed.
        Request::Resend { address, reply } => {
          reply.refuse();
          if let Some(page) = page.upgrade() {
            page.led.loads_anew(&address);
          }
          return None;
        }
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
          Request::SignIn { address, realm, reply }
        }
        other => other,
      };
      if is_set_off_by_an_agent(&hands, &request) {
        if matches!(
          request,
          Request::Dialog {
            kind: Dialog::Leave,
            ..
          }
        ) {
          heard.stays_after_all();
          asks.has_come_or_stays();
        }
        refused(&hands, &request);
        return None;
      }
      let shown = page.upgrade();
      let of_page = shown.as_ref().map(|page| &page.led.page);
      match request {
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
            // The page is in another view from here on.
            page.inside.has_another_document();
          }
          None
        }
        Request::OutsideApp { .. } => None,
        Request::Menu { of, items, reply } => {
          let items = commands::ours(&inner.upgrade()?.words, items);
          let own = page.clone();
          let reply = commands::with_our_reload(&items, reply, move || {
            if let Some(page) = own.upgrade() {
              page.load_again();
            }
          });
          asks.takes(Request::Menu { of, items, reply }, of_page)
        }
        Request::Files {
          address,
          accepts,
          many,
          folder,
          reply,
        } => {
          let is_asked = hands.keeps_agents_out(Because::HasSomethingOpen);
          let reply = Reply::new(move |given: Option<Vec<PathBuf>>| {
            drop(is_asked);
            match given {
              Some(files) => reply.give(files),
              None => reply.refuse(),
            }
          });
          let files = Request::Files {
            address,
            accepts,
            many,
            folder,
            reply,
          };
          asks.takes(files, of_page)
        }
        other => asks.takes(other, of_page),
      }
    };
    Arc::new(answer)
  }

  fn has_one_less_of(self: &Arc<Self>, name: &str) {
    let is_to_be_deleted = {
      let mut running = lock(&self.running);
      // After the end of the browser it knows of none.
      let Some(opened) = running.of_chats.get_mut(name) else {
        return;
      };
      opened.pages = opened.pages.saturating_sub(1);
      opened.pages == 0 && opened.is_to_be_deleted
    };
    if is_to_be_deleted {
      self.deletes(name);
    }
  }

  fn deletes(self: &Arc<Self>, name: &str) {
    let engine = {
      let mut running = lock(&self.running);
      let opened = running.of_chats.get_mut(name);
      if let Some(opened) = opened {
        opened.is_to_be_deleted = true;
        if opened.pages > 0 {
          return;
        }
      }
      let has_it = running.of_chats.contains_key(name);
      running.engine.clone().filter(|_| has_it)
    };
    lock(&self.allowed).remove(name);
    match engine {
      // It has its files open until it ends. What is in them goes now, and the folder later.
      Some(engine) => self.clears(&engine, name, |_| {}),
      None if IS_A_MAC => self.clears_with_an_engine(name),
      None => self.removes(vec![name.to_owned()]),
    }
  }

  fn clears(self: &Arc<Self>, engine: &Engine, name: &str, then: impl FnOnce(&Arc<Self>) + Send + 'static) {
    let own = Arc::downgrade(self);
    let data = engine.data(&Profile::kept(name));
    let of_mac = name.to_owned();
    data.clear(&[Data::All], None).then(move |cleared| {
      let Some(own) = own.upgrade() else { return };
      match cleared {
        // macOS has the stores itself, and an empty one is all that can be left.
        Ok(()) if IS_A_MAC => own.profiles.is_deleted(&of_mac),
        Ok(()) => {}
        Err(error) => tracing::warn!("a profile of the browser was not cleared: {error}"),
      }
      then(&own);
    });
  }

  fn clears_with_an_engine(self: &Arc<Self>, name: &str) {
    if let Some(engine) = self.engine() {
      self.clears(&engine, name, Self::has_one_page_less);
    }
  }

  fn removes_what_nobody_has(self: &Arc<Self>) {
    let own = self.clone();
    self.runtime.spawn_blocking(move || {
      let Some(folder) = (own.folder)() else { return };
      // Nothing is there before the first page was shown.
      let Ok(all) = fs::read_dir(folder.join(OF_WEBVIEW2)) else {
        return;
      };
      let names = all.flatten().filter_map(|entry| entry.file_name().into_string().ok());
      let names = names.filter_map(|name| name.strip_prefix(KEPT).map(str::to_owned));
      let nobodys = names.filter(|name| name.starts_with(OF_A_PROJECT) || own.profiles.is_nobodys(name));
      nobodys.for_each(|name| own.removes_folder(&folder, &name));
    });
  }

  fn removes(self: &Arc<Self>, names: Vec<String>) {
    let own = self.clone();
    self.runtime.spawn_blocking(move || {
      if let Some(folder) = (own.folder)() {
        names.iter().for_each(|name| own.removes_folder(&folder, name));
      }
    });
  }

  /// What is still held by a browser that has not quite ended goes the next time.
  fn removes_folder(&self, folder: &Path, name: &str) {
    match fs::remove_dir_all(folder.join(OF_WEBVIEW2).join(format!("{KEPT}{name}"))) {
      Err(error) if error.kind() != io::ErrorKind::NotFound => {
        tracing::info!("a profile of the browser is not removed yet: {error}");
      }
      _ => self.profiles.is_deleted(name),
    }
  }

  fn rules(&self, whose: &Whose) -> Rules {
    lock(&self.allowed)
      .entry(whose.profile().to_owned())
      .or_default()
      .clone()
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
        if running.pages > 0 || running.opened != opened {
          return;
        }
        running.of_chats.clear();
        running.engine.take()
      };
      let to_delete = own.clone();
      // It waits for the thread of the browser.
      own.runtime.spawn_blocking(move || {
        drop(engine);
        if !IS_A_MAC {
          to_delete.removes(to_delete.profiles.to_delete());
        }
      });
    });
  }
}

struct Counted {
  inner: Weak<Inner>,
  whose: Whose,
}

impl Drop for Counted {
  fn drop(&mut self) {
    if let Some(inner) = self.inner.upgrade() {
      if let Whose::OfChat(name) = &self.whose {
        inner.has_one_less_of(name);
      }
      inner.has_one_page_less();
    }
  }
}

/// For some seconds after a press a page may open something, and it is not for the person if an agent has pressed.
fn is_set_off_by_an_agent(hands: &Hands, request: &Request) -> bool {
  let opens_something = matches!(
    request,
    Request::Window { .. }
      | Request::Menu { .. }
      | Request::List { .. }
      | Request::Picker { .. }
      | Request::Files { .. }
  );
  hands.is_acting() || (opens_something && hands.were_an_agents_last())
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
    Request::Dialog {
      kind: Dialog::Leave, ..
    } => return hands.complains(words::ASKS_BEFORE_IT_IS_LEFT),
    Request::Dialog { text, .. } => Refused::Dialog(text.clone()),
    Request::Files { .. } => Refused::File,
    Request::Window { address, .. } => Refused::Window(url(address)),
    Request::Download { address, .. } => Refused::Download(url(address)),
    Request::OutsideApp { address, .. } => Refused::Program(url(address)),
    Request::Permission { .. } => return hands.complains(words::ONLY_THE_USER_ALLOWS),
    Request::SignIn { .. } => return hands.complains(words::ASKS_WHO_IT_IS),
    _ => return,
  });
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

fn follows_touches(page: &WebPage, hands: &Arc<Hands>) -> Effect {
  let (touched, hands) = (page.touched().clone(), hands.clone());
  let known = AtomicU64::new(0);
  Effect::new(move || {
    let touched = touched.get();
    if known.swap(touched, Ordering::Relaxed) != touched {
      hands.is_touched();
    }
  })
}

fn follows_what_is_made(page: &WebPage, own: &Weak<Shown>) -> Effect {
  let (made, life, own) = (page.made().clone(), page.life().clone(), own.clone());
  Effect::new(move || {
    let made = made.get();
    // What was asked of the first one waits for it, unless it could not be made at once.
    let knows_nothing = made > 1 || (made == 1 && life.get_untracked() != Life::Awake);
    if let Some(page) = own.upgrade().filter(|_| knows_nothing) {
      page.is_made_anew();
    }
  })
}

#[derive(Clone)]
struct Led {
  page: WebPage,
  heard: Arc<Heard>,
  asks: Arc<Asking>,
}

impl Led {
  fn goes_there(&self, address: &Url, loads_again: impl FnOnce(&Self)) {
    let is_at = self.page.address().with_untracked(|own| Url::parse(own));
    let is_there = self.heard.missing_address().is_none() && is_at.is_ok_and(|own| own == *address);
    // Without a place in the address the browser loads again by itself what is there already.
    match is_there && address.fragment().is_some() {
      true => {
        self.heard.is_sent(Way::To(address.to_string()));
        loads_again(self);
      }
      false => self.goes_to(address.as_str()),
    }
  }

  fn back(&self) {
    self.goes(Way::ThroughHistory, WebPage::back);
  }

  fn forward(&self) {
    self.goes(Way::ThroughHistory, WebPage::forward);
  }

  fn goes_to(&self, address: &str) {
    self.goes(Way::To(address.to_owned()), |page| page.go(address));
  }

  fn loads_again(&self) {
    self.goes(Way::Again, WebPage::reload);
  }

  fn loads_again_for_an_agent(&self) {
    let address = self.heard.address.get_untracked();
    match engine::may_send_a_form_unasked(&address) {
      true => self.loads_anew(&address),
      false => self.loads_again(),
    }
  }

  /// To a place in what is there already the browser only moves, and loads nothing.
  fn loads_anew(&self, address: &str) {
    self.goes_to(without_place(address));
  }

  fn goes(&self, way: Way, goes: impl FnOnce(&WebPage)) {
    let is_a_step = way == Way::ThroughHistory;
    // lurq_browser takes it back only once another document is there, and until then the tab could still be closed.
    set(self.page.close_wanted(), false);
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
  inside: Inside,
  led: Led,
  theme: Signal<Theme>,
  runtime: Handle,
  _listening: (Listening, Listens, complaints::Listens),
  _follows: [Effect; 5],
  _counted: Counted,
}

impl Shown {
  fn is_led(&self, leads: impl FnOnce(&Led) + Send + 'static) -> Working<()> {
    let (inside, led) = (self.inside.clone(), self.led.clone());
    Box::pin(async move {
      if !led.heard.hands().is_acting() {
        return Err(NotDone::ByPerson);
      }
      inside.begins();
      led.heard.hands().leads_the_page();
      leads(&led);
      // Answered only once the browser has heard of it, or it would be taken to rest already.
      let _ = led.page.cdp("Page.getNavigationHistory", json!({})).await;
      Ok(())
    })
  }

  fn is_made_anew(&self) {
    self.inside.watches_from_the_start();
    if self.hands().is_shared() {
      complaints::begins(&self.led.page);
    }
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
    self.led.asks.chooses(number, chosen);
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

  fn go(&self, address: &Url) {
    self.hands().leads_the_page_no_more();
    self.led.goes_there(address, Led::loads_again);
  }

  // Where it can go nowhere, the engine does nothing and tells nobody, and what is covered would stay so.
  fn back(&self) {
    if self.can_go_back().get_untracked() {
      self.hands().leads_the_page_no_more();
      self.led.back();
    }
  }

  fn forward(&self) {
    if self.can_go_forward().get_untracked() {
      self.hands().leads_the_page_no_more();
      self.led.forward();
    }
  }

  fn load_again(&self) {
    self.hands().leads_the_page_no_more();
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
    self.hands().leads_the_page_no_more();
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
    self.hands().leads_the_page_no_more();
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

  fn hands(&self) -> &Arc<Hands> {
    self.led.heard.hands()
  }

  fn finds(&self, aim: Aim) -> Working<Spot> {
    Box::pin(self.inside.clone().finds(aim))
  }

  fn does(&self, act: Act) -> Working<()> {
    match act {
      Act::Key { keys, .. } if loads_again(&keys) => self.is_led(Led::loads_again_for_an_agent),
      Act::Leave(Leaves::Back) if !self.can_go_back().get_untracked() => {
        Box::pin(async { Err(NotDone::Never(words::NOTHING_BEFORE.into())) })
      }
      Act::Leave(Leaves::Forward) if !self.can_go_forward().get_untracked() => {
        Box::pin(async { Err(NotDone::Never(words::NOTHING_AFTER.into())) })
      }
      Act::Leave(Leaves::Back) => self.is_led(Led::back),
      Act::Leave(Leaves::Forward) => self.is_led(Led::forward),
      Act::Leave(Leaves::To(address)) => {
        self.is_led(move |led| led.goes_there(&address, Led::loads_again_for_an_agent))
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

  fn is_used_by_keys(&self) -> Working<bool> {
    Box::pin(self.inside.clone().looks_for_use_by_keys())
  }

  fn remembers_the_focus(&self) -> Working<()> {
    Box::pin(self.inside.clone().remembers_the_focus())
  }

  fn leads_the_focus_back(&self) {
    self.runtime.spawn(self.inside.clone().leads_the_focus_back());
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
