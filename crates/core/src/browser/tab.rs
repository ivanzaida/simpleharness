use std::collections::HashMap;
use std::fmt;
use std::pin::pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use simpleharness_link::pages::INSIDE;
use tokio::time::{Instant, sleep_until, timeout};
use url::Url;

use super::clock::Clock;
use super::context::{Context, text};
use super::devtools::CallError;
use super::gate::{self, Gate, Way, Zone};
use super::page::{self, PageError, Site, begin};
use super::script::NewProblem;
use super::silence::{self, Patience, Silence};
use super::{Browser, BrowserError, Lease};
pub use hand::{Button, Choice, Click, Picture, Source};
pub use keys::{Held, OfTheBrowser, Pressed};
use notes::Notes;
use view::{View, Wants};

mod hand;
mod keys;
mod notes;
mod view;

/// The page's own scripts do not see it.
const WORLD: &str = "simpleharness";
const SETTLING: Duration = Duration::from_secs(10);
const SIZE: (u32, u32) = (1280, 900);
const AGAIN: Duration = Duration::from_millis(100);
/// After a press, for what comes later is most likely the page's own.
const SETTING_OFF: Duration = Duration::from_millis(300);

pub trait Host: Send + Sync {
  /// An error is the no, as a sentence.
  fn may_open<'a>(&'a self, url: &'a Url, within_this_computer: bool) -> BoxFuture<'a, Result<(), String>>;
  /// A host that only a page has named can be a whole sentence, so it gets into no sentence of ours.
  fn has_named(&self, url: &Url) -> bool;
  fn clock(&self) -> &Clock;
}

/// The page's own words are apart, for they are no more than information.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Fault {
  pub ours: String,
  pub theirs: String,
  /// It may be otherwise in a moment.
  #[serde(default)]
  again: bool,
}

impl Fault {
  pub fn new(ours: impl Into<String>) -> Self {
    Self {
      ours: ours.into(),
      ..Self::default()
    }
  }

  pub fn with(ours: impl Into<String>, theirs: impl Into<String>) -> Self {
    Self {
      ours: ours.into(),
      theirs: theirs.into(),
      again: false,
    }
  }

  pub(super) fn opening(error: PageError, named: bool) -> Self {
    if named || matches!(error, PageError::Offline) {
      Self::new(error.to_string())
    } else {
      could_not_be_opened(error.to_string())
    }
  }

  fn after(mut self, ours: &str) -> Self {
    self.ours = format!("{ours} {}", self.ours);
    self
  }
}

impl fmt::Display for Fault {
  fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
    write!(to, "{}", self.ours)?;
    match self.theirs.as_str() {
      "" => Ok(()),
      theirs => write!(to, "\n{theirs}"),
    }
  }
}

impl From<BrowserError> for Fault {
  fn from(error: BrowserError) -> Self {
    Self::new(error.to_string())
  }
}

impl From<CallError> for Fault {
  fn from(error: CallError) -> Self {
    BrowserError::from(error).into()
  }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Target {
  Number(u64),
  Selector(String),
}

impl Target {
  fn written(&self) -> Value {
    match self {
      Self::Number(number) => json!(number),
      Self::Selector(selector) => json!(selector),
    }
  }
}

pub struct Tab {
  pub id: u64,
  browser: Arc<Browser>,
  /// By how far away the hosts are that it opens. A page from the web would else be there still, in a worker or in a frame,
  /// when the way to this computer is opened for the next one.
  homes: HashMap<Zone, Home>,
  view: Option<(Zone, View)>,
  notes: Arc<Mutex<Notes>>,
  /// None is ever given twice.
  next_number: u64,
  kinds_and_names: HashMap<u64, (String, String)>,
  size: (u32, u32),
  mouse: Option<(f64, f64)>,
}

struct Home {
  context: Context,
  gate: Arc<Gate>,
  lease: Lease,
}

#[derive(Debug, Deserialize)]
pub struct Now {
  pub title: String,
  pub address: String,
}

#[derive(Deserialize)]
struct Looked {
  text: String,
  next: u64,
  #[serde(rename = "isCut")]
  is_cut: bool,
}

pub struct Look {
  pub text: String,
  pub is_cut: bool,
}

impl Tab {
  pub fn new(browser: Arc<Browser>, id: u64) -> Self {
    Self {
      id,
      browser,
      homes: HashMap::new(),
      view: None,
      notes: Arc::default(),
      next_number: 1,
      kinds_and_names: HashMap::new(),
      size: SIZE,
      mouse: None,
    }
  }

  fn notes(&self) -> MutexGuard<'_, Notes> {
    self.notes.lock().unwrap_or_else(PoisonError::into_inner)
  }

  pub fn problems(&self, behind: u64) -> Vec<NewProblem> {
    self.notes().problems(self.id, behind)
  }

  pub fn heard(&self, upto: u64) {
    self.notes().heard(upto);
  }

  pub fn left_out(&self) -> usize {
    self.notes().left_out()
  }

  pub fn take_notes(&self) -> Vec<String> {
    self.notes().take_notes()
  }

  pub fn is_gone(&self) -> bool {
    self.homes.values().any(|home| home.lease.devtools().is_gone())
  }

  /// A script begins with it or has ended. Without one nobody could be asked where the page may go.
  pub fn attend(&self, attended: bool) {
    if let Some((_, view)) = &self.view {
      view.seen.send_modify(|seen| {
        seen.attended = attended;
        seen.wants = None;
        // A script can have been stopped in the middle of `goto`.
        seen.told_to_leave = false;
      });
    }
    for home in self.homes.values() {
      home.gate.begin_anew();
    }
  }

  fn view(&self) -> Result<&View, Fault> {
    let (_, view) = self.view.as_ref().ok_or_else(|| {
      Fault::new("The page is empty still. Open an address first, as in `await page.goto(\"http://localhost:3000\")`.")
    })?;
    if view.seen.borrow().broke {
      return Err(Fault::new(
        "The page broke: it needed more memory than a page may have here, or its program failed. It can be opened again \
         with `page.goto`.",
      ));
    }
    Ok(view)
  }

  pub async fn goto(&mut self, host: &dyn Host, url: Url, limit: Duration) -> Result<(), Fault> {
    let is_there = self.view.as_ref().is_some_and(|(_, view)| {
      let seen = view.seen.borrow();
      !seen.broke && seen.site.as_ref().is_some_and(|site| site.holds(&url))
    });
    if !is_there {
      let is_here = url.host_str().is_some_and(gate::says_it_is_here);
      let asked = host.may_open(&url, is_here).await;
      asked.map_err(|no| match host.has_named(&url) {
        true => Fault::new(format!("`{}` was not opened. {no}", url.origin().ascii_serialization())),
        false => Fault::with(format!("The address was not opened. {no}"), short(&url)),
      })?;
    }
    self.go(host, url, limit).await
  }

  /// Whoever calls it has asked whether it may.
  async fn go(&mut self, host: &dyn Host, url: Url, limit: Duration) -> Result<(), Fault> {
    let not_opened = |error| Fault::opening(error, host.has_named(&url));
    let way = page::way(&url, self.browser.options.net.as_deref()).await;
    let way = way.map_err(not_opened)?;
    self.enter(way).await?;
    let until = host.clock().now() + limit;
    let view = self.view()?;
    let mut seen = view.seen.subscribe();
    let before = view.seen.borrow().documents_shown;
    view.seen.send_modify(|seen| {
      seen.site = Some(Site { asked: url.clone() });
      (seen.status, seen.kind_of_file, seen.wants) = (None, None, None);
      seen.told_to_leave = true;
    });
    let went = view.call("Page.navigate", json!({"url": url}));
    tokio::pin!(went);
    let mut answer: Option<Value> = None;
    let arrived = loop {
      {
        let seen = seen.borrow_and_update();
        if seen.broke {
          break self.view().map(drop);
        }
        if let Some(kind) = &seen.kind_of_file {
          break Err(no_page(kind));
        }
        if seen.wants.is_some() {
          break Ok(());
        }
        if let Some(answer) = &answer {
          let error = text(answer, "errorText");
          if !error.is_empty() {
            let (zone, _) = self.view.as_ref().expect("it was entered above");
            let error = page::not_opened(&url, &error, &self.homes[zone].gate, seen.status);
            break Err(not_opened(error));
          }
          // Without a document it only went to another place in the one that was there.
          if seen.documents_shown > before || answer.get("loaderId").is_none() {
            break Ok(());
          }
        }
      }
      tokio::select! {
        went = &mut went, if answer.is_none() => answer = Some(went?),
        changed = seen.changed() => changed.map_err(|_| BrowserError::Gone)?,
        () = host.clock().reaches(until) => {
          drop(view.call("Page.stopLoading", json!({})));
          let name = url.host_str().unwrap_or_default();
          let why = format!(
            "`{name}` took more than {} seconds to answer. If it is a server of the project, look at what it prints.",
            limit.as_secs_f32()
          );
          break Err(if host.has_named(&url) { Fault::new(why) } else { could_not_be_opened(why) });
        }
      }
    };
    self.view()?.seen.send_modify(|seen| seen.told_to_leave = false);
    arrived?;
    self.settle(host).await
  }

  async fn enter(&mut self, way: Way) -> Result<(), Fault> {
    let zone = way.from();
    if let Some((_, view)) = &self.view {
      let mut goes = false;
      view.seen.send_if_modified(|seen| {
        goes = seen.wants.take().is_some() || seen.awaits.is_some();
        false
      });
      if goes {
        drop(view.call("Page.stopLoading", json!({})));
      }
    }
    let answers = match &self.view {
      Some((at, view)) if *at == zone && !view.seen.borrow().broke => is_awake(view).await,
      _ => false,
    };
    if !answers {
      self.view = None;
      if !self.homes.contains_key(&zone) {
        let home = self.browser.home(&way).await?;
        self.homes.insert(zone, home);
      }
      let home = &self.homes[&zone];
      let devtools = home.lease.devtools();
      let view = View::open(devtools, &home.context, &home.gate, &self.notes);
      let view = async { Ok::<_, BrowserError>(view.await?) };
      let view = self.browser.answers(devtools, view).await?;
      self.view = Some((zone, view));
      self.mouse = None;
      self.resize().await?;
    }
    self.homes[&zone].gate.allow(way);
    Ok(())
  }

  pub async fn rest(&mut self, host: &dyn Host) -> Result<(), Fault> {
    match self.is_leaving() {
      true => self.settle(host).await,
      false => Ok(()),
    }
  }

  pub async fn settle(&mut self, host: &dyn Host) -> Result<(), Fault> {
    let until = host.clock().now() + SETTLING;
    let began = Instant::now();
    let unsettled_since = self.view()?.seen.borrow().unsettled_since;
    let set_off = unsettled_since.unwrap_or(began)..began + SETTING_OFF;
    loop {
      // Whatever a press has set off is known once the page has answered something.
      let calm = self.is_calm().await?;
      self.follow(host).await?;
      let view = self.view()?;
      let mut seen = view.seen.subscribe();
      let (leaves, most) = {
        let seen = seen.borrow_and_update();
        let leaves = seen
          .leaving
          .map(|until| until.saturating_duration_since(Instant::now()))
          .filter(|left| !left.is_zero());
        let loads = !seen.loaded && !seen.is_restless && !seen.address.starts_with("about:");
        let fetches = seen.fetches(|since| !seen.is_restless || set_off.contains(&since));
        let most = match (leaves, loads, fetches) {
          (Some(left), ..) => Some(left),
          (_, true, _) => Some(SETTLING),
          (.., Some(left)) => Some(left),
          _ if calm => None,
          _ => Some(AGAIN),
        };
        (leaves.is_some(), most)
      };
      let now = host.clock().now();
      let Some(most) = most.filter(|_| now < until) else {
        view.seen.send_if_modified(|seen| {
          seen.unsettled_since = None;
          seen.is_restless |= most.is_some() && !leaves;
          false
        });
        return Ok(());
      };
      tokio::select! {
        changed = seen.changed() => changed.map_err(|_| BrowserError::Gone)?,
        () = host.clock().reaches((now + most).min(until)) => {}
      }
    }
  }

  async fn follow(&mut self, host: &dyn Host) -> Result<(), Fault> {
    let mut wants = None;
    self.view()?.seen.send_if_modified(|seen| {
      wants = seen.wants.take();
      if wants.is_some() {
        seen.leaving = None;
      }
      false
    });
    let Some(wants) = wants else {
      return Ok(());
    };
    let url = &wants.url;
    let is_here = self.view.as_ref().is_some_and(|(zone, _)| *zone == Zone::Here);
    let asked = host
      .may_open(url, is_here && url.host_str().is_some_and(gate::says_it_is_here))
      .await;
    if let Err(no) = asked {
      if wants.request.is_none() {
        drop(self.view()?.call("Page.navigate", json!({"url": "about:blank"})));
      }
      return Err(Fault::with(
        format!("The page wanted to go on to another site, which was not opened. {no}"),
        format!("It wanted to go to {}", short(url)),
      ));
    }
    Box::pin(self.go_on(host, wants)).await
  }

  async fn go_on(&mut self, host: &dyn Host, wants: Wants) -> Result<(), Fault> {
    let Wants { url, request, posts } = wants;
    let there = |fault: Fault| Fault {
      theirs: format!("It wanted to go to {}\n{}", short(&url), fault.theirs)
        .trim_end()
        .into(),
      ..fault.after("The page went on to another site.")
    };
    let way = page::way(&url, self.browser.options.net.as_deref()).await;
    let way = way.map_err(|error| there(Fault::opening(error, false)))?;
    let (zone, view) = self.view.as_ref().expect("it wanted something");
    match request {
      Some(request) if *zone == way.from() => {
        self.homes[zone].gate.allow(way);
        view.seen.send_modify(|seen| {
          seen.site = Some(Site { asked: url.clone() });
          seen.sets_out(url);
        });
        request.go_on();
        self.settle(host).await
      }
      // Out of the page's reach the address is opened anew, and what was sent along with it does not come along.
      _ if posts => Err(there(Fault::new(
        "It wanted to send a form from this computer into the web or the other way round, which is not done here.",
      ))),
      request => {
        drop(request);
        self.go(host, url.clone(), SETTLING).await.map_err(there)
      }
    }
  }

  async fn inside<T: DeserializeOwned>(&mut self, call: &str) -> Result<T, Fault> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Said<T> {
      Fault { fault: Fault },
      Good(T),
    }
    let mut said = self.ran(call).await?.ok_or_else(|| self.on_its_way())?;
    self.keeps_numbers(&mut said);
    match Said::<T>::deserialize(said) {
      Ok(Said::Good(good)) => Ok(good),
      Ok(Said::Fault { fault }) => Err(fault),
      Err(error) => {
        tracing::warn!(error = begin(&error.to_string()), "a page was not understood");
        Err(not_understood())
      }
    }
  }

  fn keeps_numbers(&mut self, said: &mut Value) {
    if let Some(next) = said["next"].as_u64() {
      self.next_number = self.next_number.max(next);
    }
    if let Some(Ok(names)) = said.get_mut("names").map(|names| Vec::deserialize(names.take())) {
      if self.kinds_and_names.len() > 20_000 {
        self.kinds_and_names.clear();
      }
      let named = |(number, kind, name): (u64, String, String)| (number, (kind, name));
      self.kinds_and_names.extend(names.into_iter().map(named));
    }
  }

  /// `None` if the page is being left and hears of nothing any more.
  async fn ran(&self, call: &str) -> Result<Option<Value>, Fault> {
    let mut left = 5;
    loop {
      match self.answered(self.run(self.view()?, call)).await? {
        None => return Ok(None),
        Some(Ok(value)) => return Ok(Some(value)),
        Some(Err(CallError::Refused { message, .. })) if left > 0 => {
          // Another document has taken the place of the one that was asked.
          tracing::debug!(error = begin(&message), "a page was asked again");
          left -= 1;
          tokio::time::sleep(AGAIN).await;
        }
        Some(Err(error)) => return Err(error.into()),
      }
    }
  }

  /// `None` if the page is being left before it has answered.
  async fn answered<T>(
    &self,
    work: impl Future<Output = Result<T, CallError>>,
  ) -> Result<Option<Result<T, CallError>>, Fault> {
    let mut seen = self.view()?.seen.subscribe();
    let mut work = pin!(work);
    let began = Instant::now();
    let silent = |view: &View| silence::is_too_long(view.devtools.clone(), view.session.clone(), Patience::default());
    let mut too_long = pin!(silent(self.view()?));
    loop {
      // It has the view's own words for a page that broke.
      let view = self.view()?;
      let is_left = {
        let seen = seen.borrow_and_update();
        if seen.wants.is_some() {
          return Ok(None);
        }
        seen.awaits.is_some()
      };
      if is_left {
        too_long.set(silent(view));
      }
      tokio::select! {
        biased;
        answer = &mut work => return Ok(Some(answer)),
        changed = seen.changed() => changed.map_err(|_| BrowserError::Gone)?,
        () = sleep_until(began + SETTLING), if is_left => return Ok(None),
        silence = &mut too_long, if !is_left => {
          view.interrupt();
          return Err(does_not_answer(silence));
        }
      }
    }
  }

  fn on_its_way(&self) -> Fault {
    let seen = self.view.as_ref().map(|(_, view)| view.seen.borrow());
    let to = seen.and_then(|seen| {
      let wanted = seen.wants.as_ref().map(|wants| &wants.url);
      seen.awaits.as_ref().or(wanted).cloned()
    });
    Fault {
      ours: "The page is on its way to another address, where nothing has answered yet. Wait for it with \
             `page.waitForURL`, or open something else with `page.goto`."
        .into(),
      theirs: to.map_or(String::new(), |to| format!("It is on its way to {}", short(&to))),
      again: true,
    }
  }

  /// `false` if the page was just being left.
  async fn is_calm(&self) -> Result<bool, Fault> {
    match self.answered(self.run(self.view()?, "calm(60, 1000)")).await? {
      Some(Ok(_)) => Ok(true),
      Some(Err(CallError::Gone)) => Err(BrowserError::Gone.into()),
      Some(Err(_)) | None => Ok(false),
    }
  }

  async fn world(&self, view: &View) -> Result<Value, CallError> {
    let world = json!({"frameId": view.target, "worldName": WORLD});
    let mut world = view.call("Page.createIsolatedWorld", world).await?;
    Ok(world["executionContextId"].take())
  }

  async fn run(&self, view: &View, call: &str) -> Result<Value, CallError> {
    let world = self.world(view).await?;
    let script = format!(
      "(globalThis.harness ??= {INSIDE}()).begin({}); globalThis.harness.{call}",
      self.next_number
    );
    let ran = json!({
      "expression": script,
      "contextId": world,
      "returnByValue": true,
      "awaitPromise": true,
    });
    let mut ran = view.call("Runtime.evaluate", ran).await?;
    match ran.get("exceptionDetails") {
      None => Ok(ran["result"]["value"].take()),
      Some(wrong) => {
        tracing::warn!(error = begin(&wrong.to_string()), "a script of ours failed in a page");
        Err(CallError::Refused {
          method: "Runtime.evaluate",
          message: "a script failed in this page".into(),
        })
      }
    }
  }

  async fn patiently<T: DeserializeOwned>(&mut self, host: &dyn Host, until: Duration, call: &str) -> Result<T, Fault> {
    loop {
      self.arrive(host, until).await?;
      match self.inside(call).await {
        Err(fault) if fault.again && host.clock().now() < until => tokio::time::sleep(AGAIN).await,
        done => return done,
      }
    }
  }

  /// Before the page is asked for anything: it cannot answer as long as another document is awaited.
  async fn arrive(&mut self, host: &dyn Host, until: Duration) -> Result<(), Fault> {
    loop {
      self.follow(host).await?;
      let mut seen = self.view()?.seen.subscribe();
      if seen.borrow_and_update().awaits.is_none() {
        return Ok(());
      }
      tokio::select! {
        changed = seen.changed() => changed.map_err(|_| BrowserError::Gone)?,
        () = host.clock().reaches(until) => return Err(self.on_its_way()),
      }
    }
  }

  fn meant(&self, target: &Target) -> String {
    let was = match target {
      Target::Number(number) => self.kinds_and_names.get(number),
      Target::Selector(_) => None,
    };
    let was = was.map(|(kind, name)| json!({"kind": kind, "name": name}));
    format!("{}, {}", target.written(), was.unwrap_or_default())
  }

  pub async fn look(&mut self, host: &dyn Host, target: Option<&Target>) -> Result<Look, Fault> {
    let until = Self::until(host, None);
    self.arrive(host, until).await?;
    self.is_a_page()?;
    let target = target.map_or("null, null".into(), |target| self.meant(target));
    let looked: Looked = self.patiently(host, until, &format!("look({target})")).await?;
    self.next_number = looked.next;
    Ok(Look {
      text: looked.text,
      is_cut: looked.is_cut,
    })
  }

  fn is_a_page(&self) -> Result<(), Fault> {
    let seen = self.view()?.seen.borrow();
    match seen.is_error_page {
      true => Err(Fault::with(
        "There is no page to look at: the last address could not be opened. Go on with `page.goto`.",
        format!("The last address: {}", begin(&seen.address)),
      )),
      false => Ok(()),
    }
  }

  /// `None` if nothing was opened yet, or if the page does not answer.
  pub async fn now(&self) -> Option<Now> {
    let view = self.view().ok()?;
    let is_silent = {
      let seen = view.seen.borrow();
      seen.is_error_page || seen.awaits.is_some()
    };
    if is_silent {
      return None;
    }
    let now = timeout(Duration::from_secs(2), self.run(view, "now()")).await;
    Now::deserialize(now.ok()?.ok()?).ok()
  }

  pub fn address(&self) -> Option<String> {
    let (_, view) = self.view.as_ref()?;
    let address = view.seen.borrow().address.clone();
    (!address.is_empty()).then_some(address)
  }

  pub fn goes_to(&self) -> Option<String> {
    let (_, view) = self.view.as_ref()?;
    let seen = view.seen.borrow();
    seen.awaits.as_ref().map(Url::to_string)
  }

  pub fn is_loading(&self) -> bool {
    self.view.as_ref().is_some_and(|(_, view)| {
      let seen = view.seen.borrow();
      !seen.loaded && !seen.is_error_page && !seen.broke && seen.address.starts_with("http")
    })
  }

  pub fn site(&self) -> Option<Url> {
    let (_, view) = self.view.as_ref()?;
    let seen = view.seen.borrow();
    Some(seen.site.as_ref()?.asked.clone())
  }

  async fn resize(&self) -> Result<(), Fault> {
    let (width, height) = self.size;
    let size = json!({"width": width, "height": height, "deviceScaleFactor": 1, "mobile": false});
    self.input("Emulation.setDeviceMetricsOverride", size).await
  }
}

impl Browser {
  async fn home(&self, way: &Way) -> Result<Home, BrowserError> {
    let lease = self.lease().await?;
    let gate = Gate::open(Some(way.clone()), self.options.net.clone()).await;
    let gate = gate.map_err(|error| BrowserError::Gate(error.to_string()))?;
    let devtools = lease.devtools().clone();
    let context = async { Ok::<_, BrowserError>(Context::open(&devtools, gate.port()).await?) };
    let context = self.answers(&devtools, context).await?;
    Ok(Home {
      context,
      gate: Arc::new(gate),
      lease,
    })
  }
}

/// A page whose script never lets go would not go to another address either.
async fn is_awake(view: &View) -> bool {
  for _ in 0..2 {
    let one = view.call("Runtime.evaluate", json!({"expression": "1"}));
    if let Ok(answered) = timeout(Duration::from_millis(1_500), one).await {
      return answered.is_ok();
    }
    view.interrupt();
  }
  false
}

fn not_understood() -> Fault {
  Fault::new("What the page shows was not understood.")
}

fn does_not_answer(silence: Silence) -> Fault {
  match silence {
    Silence::Works => Fault::new(
      "A script of the page works without end, so the page answers nothing. It was stopped, which may not have helped: \
       open the page again with `page.goto`, and look for a loop in its script.",
    ),
    Silence::Waits(long) => Fault::new(format!(
      "The page has not answered for {} seconds, so what it was doing was stopped. Either a script of it waits for \
       something and lets nothing else in, or this computer has too much to do at the moment. Look whether the page is \
       as you expect it, and if it still does not answer, open it again with `page.goto`.",
      long.as_secs()
    )),
  }
}

fn could_not_be_opened(why: String) -> Fault {
  Fault::with("The address could not be opened.", why)
}

fn no_page(kind: &str) -> Fault {
  let ours = "The address leads to a file and not to a page. Nothing is downloaded here. If you need it, load it into the \
              workspace with `run_command` and look at it there.";
  match kind {
    "" => Fault::new(ours),
    kind => Fault::with(ours, format!("The kind of the file: {}", Notes::short(kind))),
  }
}

fn short(url: &Url) -> &str {
  begin(url.as_str())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn browser_page_keeps_the_numbers_of_an_error_that_a_press_ends_with() {
    let mut tab = Tab::new(Browser::new(), 1);
    let mut said = json!({
      "fault": {"ours": "Something else lies over it.", "theirs": "[6 button \"Agree\"]", "again": true},
      "names": [[6, "button", "Agree"]],
      "next": 7,
    });
    tab.keeps_numbers(&mut said);
    assert_eq!(tab.next_number, 7);
    assert!(tab.meant(&Target::Number(6)).contains("Agree"));
    assert_eq!(said["fault"]["again"], true);
  }
}
