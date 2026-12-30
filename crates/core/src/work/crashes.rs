use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use reqwest::{Client, StatusCode, redirect};
use serde_json::{Value, json};
use simpleharness_link::crash::{self, Broke, Crash};
use simpleharness_link::messages::Refusal;
use simpleharness_link::settings::{Change, CrashReports};
use simpleharness_link::told;
use tokio::sync::{Mutex as InTurn, MutexGuard, oneshot, watch};
use tokio::task::{JoinSet, spawn_blocking};
use url::Url;

use super::refusal::refused;
use crate::here::past_proxy;
use crate::settings::SettingsStore;
use crate::update::Updates;

const ADDRESS: &str = "https://errors.lurq.dev/api/4/store/";
/// It only lets one send, and stands in every copy of the app.
const KEY: &str = "b4c10ab5152a47f3a4cf0a44124323e2";
const PATIENCE: Duration = Duration::from_secs(20);
/// Of those that nobody has asked for, also over several runs of the runner.
const MOST_TRIES: u32 = 5;
/// Where a linker puts a program. Windows moves it at each start, and where to is nobody's business.
const BEGINS: u64 = 0x1_4000_0000;

struct NotSent {
  why: String,
  is_for_good: bool,
}

impl NotSent {
  fn now(why: String) -> Self {
    Self {
      why,
      is_for_good: false,
    }
  }
}

#[derive(Clone)]
pub struct Reports {
  address: String,
}

impl Reports {
  /// Only of a copy that the installer has put there: nobody has the PDBs of another one.
  pub fn of_this_computer() -> Option<Self> {
    Updates::of_this_computer().map(|_| Self {
      address: ADDRESS.into(),
    })
  }

  #[cfg(feature = "testing")]
  pub fn of_a_test(address: &str) -> Self {
    Self {
      address: address.into(),
    }
  }

  async fn send(&self, crash: &Crash) -> Result<(), NotSent> {
    let address = Url::parse(&self.address).map_err(|error| NotSent::now(error.to_string()))?;
    let client = Client::builder().timeout(PATIENCE).redirect(redirect::Policy::none());
    let sent = async {
      let who = format!("Sentry sentry_version=7, sentry_client=simpleharness/1, sentry_key={KEY}");
      let client = past_proxy(client, &address).build()?;
      let asked = client
        .post(address.clone())
        .header("X-Sentry-Auth", who)
        .json(&event(crash));
      asked.send().await
    };
    let answer = sent.await;
    let status = answer
      .map_err(|error: reqwest::Error| NotSent::now(error.without_url().to_string()))?
      .status();
    let may_be_later = [StatusCode::REQUEST_TIMEOUT, StatusCode::TOO_MANY_REQUESTS];
    match status.is_success() {
      true => Ok(()),
      false => Err(NotSent {
        why: status.to_string(),
        is_for_good: status.is_client_error() && !may_be_later.contains(&status),
      }),
    }
  }
}

fn event(crash: &Crash) -> Value {
  let (what, place) = match &crash.broke {
    Broke::At(place) => ("Panic", place.as_str()),
    Broke::Somewhere => ("Panic", "a place that is not known"),
    Broke::EndedWith(code) => ("Ended by Windows", code.as_str()),
  };
  let begins = format!("{BEGINS:#x}");
  // The innermost comes last.
  let frames = crash.way.iter().rev().map(|place| {
    json!({
      "instruction_addr": format!("{:#x}", BEGINS + u64::from(*place)),
      "image_addr": begins,
      "in_app": true,
    })
  });
  let mut broken = json!({ "type": what, "value": place });
  if !crash.way.is_empty() {
    broken["stacktrace"] = json!({ "frames": frames.collect::<Vec<_>>() });
  }
  let mut event = json!({
    "event_id": crash.number,
    "timestamp": crash.second(),
    "platform": "native",
    "level": "fatal",
    "environment": "production",
    "release": format!("simpleharness@{}", crash.version),
    "tags": { "program": crash.program },
    "fingerprint": [crash.program, what, place],
    "contexts": {
      "os": { "type": "os", "name": crash.system },
      "device": { "type": "device", "arch": crash.arch },
    },
    "exception": { "values": [broken] },
  });
  if let Some(build) = &crash.build {
    event["debug_meta"] = json!({ "images": [{
      "type": "pe",
      "debug_id": build,
      "code_file": format!("{}.exe", crash.program),
      "image_addr": begins,
    }] });
  }
  event
}

struct Underway {
  number: String,
  /// How often something had been chosen when a person wanted all to be sent.
  always: Option<u64>,
}

struct Claim {
  own: Arc<Crashes>,
}

impl Drop for Claim {
  fn drop(&mut self) {
    self.own.underway.send_replace(None);
  }
}

pub struct Crashes {
  reports: Option<Reports>,
  data: PathBuf,
  settings: Arc<SettingsStore>,
  now: watch::Sender<Option<Box<Crash>>>,
  /// Each window that comes waits for this one, so nothing is sent while it is held.
  in_turn: InTurn<()>,
  choices: InTurn<u64>,
  /// Only whoever has the [`Claim`] sends, and there is one.
  underway: watch::Sender<Option<Underway>>,
  /// For a folder in which that cannot be written down.
  settled: Mutex<HashSet<String>>,
  sends: Mutex<JoinSet<()>>,
}

impl Crashes {
  pub fn new(reports: Option<Reports>, data: &Path, settings: Arc<SettingsStore>) -> Arc<Self> {
    Arc::new(Self {
      reports,
      data: data.to_owned(),
      settings,
      now: watch::Sender::new(None),
      in_turn: InTurn::default(),
      choices: InTurn::default(),
      underway: watch::Sender::new(None),
      settled: Mutex::default(),
      sends: Mutex::default(),
    })
  }

  pub fn follow(&self) -> watch::Receiver<Option<Box<Crash>>> {
    self.now.subscribe()
  }

  /// A window breaks while this runner goes on, so each one that comes is a reason to look.
  pub async fn look(self: &Arc<Self>) {
    if self.reports.is_none() {
      return;
    }
    if let Some((crash, claim)) = self.decides(None).await {
      let own = self.clone();
      self.spawn(async move { own.sends_by_itself(crash, claim).await });
    }
  }

  /// Held while a choice is saved, so that an answer from before it does not undo it.
  pub async fn chooses(&self) -> MutexGuard<'_, u64> {
    let mut choices = self.choices.lock().await;
    *choices += 1;
    choices
  }

  /// Gives back what is to be sent without a question, unless it is the one that was just tried.
  async fn decides(self: &Arc<Self>, tried: Option<&str>) -> Option<(Box<Crash>, Claim)> {
    let _turn = self.in_turn.lock().await;
    let Some(crash) = self.found().await else {
      self.says(None);
      return None;
    };
    match self.settings.now().general.crash_reports {
      CrashReports::Never => {
        self.settles(&crash).await;
        self.says(None);
        None
      }
      _ if self.is_underway(&crash.number) => {
        let is_asked_about = self.asks_about(&crash);
        self.says(is_asked_about.then_some(crash));
        None
      }
      CrashReports::Ask => {
        self.says(Some(crash));
        None
      }
      CrashReports::Always => {
        self.says(None);
        let is_tried = tried == Some(&*crash.number);
        let claim = (!is_tried).then(|| self.claims(&crash.number, None)).flatten()?;
        Some((crash, claim))
      }
    }
  }

  async fn sends_by_itself(self: &Arc<Self>, crash: Box<Crash>, claim: Claim) {
    let mut next = Some((crash, claim));
    while let Some((crash, claim)) = next {
      self.tries(&crash).await;
      drop(claim);
      next = self.decides(Some(&crash.number)).await;
    }
  }

  async fn tries(&self, crash: &Crash) {
    let Some(reports) = &self.reports else { return };
    let counted = {
      let (data, crash) = (self.data.clone(), crash.clone());
      spawn_blocking(move || crash::count_try(&data, &crash)).await
    };
    let tries = match counted {
      Ok(Ok(tries)) => tries,
      Ok(Err(error)) => {
        tracing::warn!(%error, "a crash is not reported, for its tries cannot be counted");
        return;
      }
      Err(_) => return,
    };
    if tries > MOST_TRIES {
      self.settles(crash).await;
      return;
    }
    let mut settings = self.settings.follow();
    let sent = tokio::select! {
      biased;
      _ = settings.wait_for(|settings| settings.general.crash_reports == CrashReports::Never) => return,
      sent = reports.send(crash) => sent,
    };
    match sent {
      Ok(()) => self.settles(crash).await,
      Err(NotSent { why, is_for_good }) => {
        let is_given_up = is_for_good || tries == MOST_TRIES;
        tracing::warn!(why, is_given_up, "a crash is not reported");
        if is_given_up {
          self.settles(crash).await;
        }
      }
    }
  }

  /// Goes on without the window that has asked for it: what was sent may not be sent again.
  pub async fn send(self: &Arc<Self>, crash: Box<Crash>, always: bool) -> Result<(), Refusal> {
    let choices = *self.choices.lock().await;
    let always = always.then_some(choices);
    let claim = loop {
      {
        let _turn = self.in_turn.lock().await;
        if !self.asks_about(&crash) {
          return Ok(());
        }
        if let Some(claim) = self.claims(&crash.number, always) {
          break claim;
        }
      }
      if self.joins(&crash.number, always) {
        self.until_not_underway(&crash.number).await;
        return match self.asks_about(&crash) {
          true => Err(not_sent()),
          false => Ok(()),
        };
      }
      let _ = self.underway.subscribe().wait_for(Option::is_none).await;
    };
    let (done, result) = oneshot::channel();
    let own = self.clone();
    self.spawn(async move {
      let sent = own.sends_as_asked(&crash).await;
      drop(claim);
      let next = own.decides(Some(&crash.number)).await;
      let _ = done.send(sent);
      if let Some((crash, claim)) = next {
        own.sends_by_itself(crash, claim).await;
      }
    });
    result.await.unwrap_or_else(|_| Err(not_sent()))
  }

  async fn sends_as_asked(&self, crash: &Crash) -> Result<(), Refusal> {
    let Some(reports) = &self.reports else { return Ok(()) };
    if let Err(NotSent { why, .. }) = reports.send(crash).await {
      tracing::warn!(why, "a crash is not reported");
      return Err(not_sent());
    }
    self.settles(crash).await;
    if self.asks_about(crash) {
      self.says(None);
    }
    let always = self.underway.borrow().as_ref().and_then(|underway| underway.always);
    let choices = self.choices.lock().await;
    if always == Some(*choices) {
      let change = Change::CrashReports(CrashReports::Always);
      self.settings.change(change).await?;
    }
    Ok(())
  }

  pub async fn forget(&self, number: &str) {
    let _turn = self.in_turn.lock().await;
    let asked = self.now.borrow().clone().filter(|crash| crash.number == number);
    if let Some(crash) = asked {
      self.settles(&crash).await;
      self.says(None);
    }
  }

  fn asks_about(&self, crash: &Crash) -> bool {
    self.now.borrow().as_deref() == Some(crash)
  }

  fn claims(self: &Arc<Self>, number: &str, always: Option<u64>) -> Option<Claim> {
    let is_claimed = self.underway.send_if_modified(|underway| {
      let is_free = underway.is_none();
      if is_free {
        *underway = Some(Underway {
          number: number.to_owned(),
          always,
        });
      }
      is_free
    });
    is_claimed.then(|| Claim { own: self.clone() })
  }

  fn joins(&self, number: &str, always: Option<u64>) -> bool {
    let mut is_joined = false;
    self.underway.send_if_modified(|underway| {
      if let Some(underway) = underway.as_mut().filter(|underway| underway.number == number) {
        underway.always = always.or(underway.always);
        is_joined = true;
      }
      false
    });
    is_joined
  }

  fn is_underway(&self, number: &str) -> bool {
    let underway = self.underway.borrow();
    underway.as_ref().is_some_and(|underway| underway.number == number)
  }

  async fn until_not_underway(&self, number: &str) {
    let mut underway = self.underway.subscribe();
    let is_over = |underway: &Option<Underway>| underway.as_ref().is_none_or(|underway| underway.number != number);
    let _ = underway.wait_for(is_over).await;
  }

  fn spawn(&self, work: impl Future<Output = ()> + Send + 'static) {
    let mut sends = self.sends.lock().unwrap_or_else(PoisonError::into_inner);
    while sends.try_join_next().is_some() {}
    sends.spawn(work);
  }

  async fn found(&self) -> Option<Box<Crash>> {
    let data = self.data.clone();
    let found = match spawn_blocking(move || crash::find(&data)).await {
      Ok(Ok(found)) => found?,
      Ok(Err(error)) => {
        tracing::warn!(%error, "nobody knows whether something has crashed");
        return None;
      }
      Err(_) => return None,
    };
    let settled = self.settled.lock().unwrap_or_else(PoisonError::into_inner);
    (!settled.contains(&found.number)).then(|| Box::new(found))
  }

  async fn settles(&self, crash: &Crash) {
    let mut settled = self.settled.lock().unwrap_or_else(PoisonError::into_inner);
    settled.insert(crash.number.clone());
    drop(settled);
    let (data, crash) = (self.data.clone(), crash.clone());
    if let Ok(Err(error)) = spawn_blocking(move || crash::settle(&data, &crash)).await {
      tracing::warn!(%error, "a crash cannot be forgotten");
    }
  }

  fn says(&self, crash: Option<Box<Crash>>) {
    self.now.send_if_modified(|now| {
      let is_other = *now != crash;
      *now = crash;
      is_other
    });
  }
}

fn not_sent() -> Refusal {
  refused(told!("crash.not_sent"))
}

#[cfg(test)]
mod tests {
  use super::*;

  fn crash(broke: Broke, way: &[u32]) -> Crash {
    Crash {
      number: "a446c9e83f3745a99e59d0ca2c5012ce".into(),
      program: "simpleharness".into(),
      version: "1.0.0".into(),
      arch: "x86_64".into(),
      build: Some("63899386-2a1c-1dcb-4c4c-44205044422e-1".into()),
      system: "Windows 11, 26300".into(),
      when: 1_798_634_000_500,
      broke,
      way: way.to_vec(),
    }
  }

  #[test]
  fn event_has_the_innermost_place_last_and_the_build_as_glitchtip_finds_it() {
    let event = event(&crash(Broke::At("app/src/start.rs:12".into()), &[0x10, 0x2000]));
    let broken = &event["exception"]["values"][0];
    assert_eq!(broken["value"], "app/src/start.rs:12");
    let frames = broken["stacktrace"]["frames"].as_array().unwrap();
    let places: Vec<_> = frames
      .iter()
      .map(|frame| frame["instruction_addr"].as_str().unwrap())
      .collect();
    assert_eq!(places, ["0x140002000", "0x140000010"]);
    let image = &event["debug_meta"]["images"][0];
    assert_eq!(
      (&image["type"], &image["image_addr"]),
      (&json!("pe"), &json!("0x140000000"))
    );
    assert_eq!(image["debug_id"], "63899386-2a1c-1dcb-4c4c-44205044422e-1");
    assert_eq!(event["release"], "simpleharness@1.0.0");
    assert_eq!(event["timestamp"], 1_798_634_000);
  }

  #[test]
  fn event_of_a_program_that_windows_has_ended_has_no_way() {
    let event = event(&crash(Broke::EndedWith("0xc0000409".into()), &[]));
    let broken = &event["exception"]["values"][0];
    assert_eq!(
      (&broken["type"], &broken["value"]),
      (&json!("Ended by Windows"), &json!("0xc0000409"))
    );
    assert!(broken.get("stacktrace").is_none());
  }
}
