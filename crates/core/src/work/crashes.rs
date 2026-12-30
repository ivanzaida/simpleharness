use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use reqwest::{Client, redirect};
use serde_json::{Value, json};
use simpleharness_link::crash::{self, Broke, Crash};
use simpleharness_link::messages::Refusal;
use simpleharness_link::settings::{Change, CrashReports};
use simpleharness_link::told;
use tokio::sync::{Mutex as InTurn, watch};
use tokio::task::spawn_blocking;
use tokio_util::task::AbortOnDropHandle;
use url::Url;

use super::refusal::refused;
use crate::here::past_proxy;
use crate::settings::SettingsStore;
use crate::update::Updates;

const ADDRESS: &str = "https://errors.lurq.dev/api/4/store/";
/// It only lets one send, and stands in every copy of the app.
const KEY: &str = "b4c10ab5152a47f3a4cf0a44124323e2";
const PATIENCE: Duration = Duration::from_secs(20);
/// Where a linker puts a program. Windows moves it at each start, and where to is nobody's business.
const BEGINS: u64 = 0x1_4000_0000;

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

  async fn send(&self, crash: &Crash) -> Result<(), String> {
    let address = Url::parse(&self.address).map_err(|error| error.to_string())?;
    let client = Client::builder().timeout(PATIENCE).redirect(redirect::Policy::none());
    let sent = async {
      let who = format!("Sentry sentry_version=7, sentry_client=simpleharness/1, sentry_key={KEY}");
      let client = past_proxy(client, &address).build()?;
      let asked = client
        .post(address.clone())
        .header("X-Sentry-Auth", who)
        .json(&event(crash));
      asked.send().await?.error_for_status()
    };
    let answer = sent.await.map_err(|error| error.without_url().to_string())?;
    match answer.status().is_success() {
      true => Ok(()),
      false => Err(answer.status().to_string()),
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
    "timestamp": crash.when as f64 / 1000.0,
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

pub struct Crashes {
  reports: Option<Reports>,
  data: PathBuf,
  settings: Arc<SettingsStore>,
  now: watch::Sender<Option<Box<Crash>>>,
  in_turn: InTurn<()>,
  sends: Mutex<Option<AbortOnDropHandle<()>>>,
}

impl Crashes {
  pub fn new(reports: Option<Reports>, data: &Path, settings: Arc<SettingsStore>) -> Arc<Self> {
    Arc::new(Self {
      reports,
      data: data.to_owned(),
      settings,
      now: watch::Sender::new(None),
      in_turn: InTurn::default(),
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
    let _turn = self.in_turn.lock().await;
    let found = self.found().await;
    let asks = match (self.settings.now().general.crash_reports, found) {
      (_, None) => None,
      (CrashReports::Ask, Some(crash)) => Some(crash),
      (CrashReports::Never, Some(crash)) => {
        self.forgets(&crash.number).await;
        None
      }
      (CrashReports::Always, Some(crash)) => {
        self.sends_by_itself(crash);
        None
      }
    };
    self.says(asks);
  }

  fn sends_by_itself(self: &Arc<Self>, crash: Box<Crash>) {
    let mut sends = self.sends.lock().unwrap_or_else(PoisonError::into_inner);
    if sends.as_ref().is_some_and(|sends| !sends.is_finished()) {
      return;
    }
    let own = self.clone();
    *sends = Some(AbortOnDropHandle::new(tokio::spawn(async move {
      if let Err(error) = own.sends(&crash).await {
        tracing::warn!(
          error,
          "a crash is not reported, and is tried again with the next window"
        );
      }
    })));
  }

  /// What is being sent holds the settings, and with them the database. The crash stays, and the next runner sends it.
  pub async fn close(&self) {
    let sends = self.sends.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(sends) = sends {
      sends.abort();
      let _ = sends.await;
    }
  }

  pub async fn send(&self, number: &str, always: bool) -> Result<(), Refusal> {
    let _turn = self.in_turn.lock().await;
    let Some(crash) = self.asks_about(number) else {
      return Ok(());
    };
    if let Err(error) = self.sends(&crash).await {
      tracing::warn!(error, "a crash is not reported");
      return Err(refused(told!("crash.not_sent")));
    }
    self.says(None);
    if always {
      let change = Change::CrashReports(CrashReports::Always);
      self.settings.change(change).await?;
    }
    Ok(())
  }

  pub async fn forget(&self, number: &str) {
    let _turn = self.in_turn.lock().await;
    if self.asks_about(number).is_some() {
      self.forgets(number).await;
      self.says(None);
    }
  }

  fn asks_about(&self, number: &str) -> Option<Box<Crash>> {
    self.now.borrow().clone().filter(|crash| crash.number == number)
  }

  async fn sends(&self, crash: &Crash) -> Result<(), String> {
    let Some(reports) = &self.reports else { return Ok(()) };
    reports.send(crash).await?;
    self.forgets(&crash.number).await;
    Ok(())
  }

  async fn found(&self) -> Option<Box<Crash>> {
    let data = self.data.clone();
    match spawn_blocking(move || crash::find(&data)).await {
      Ok(Ok(found)) => found.map(Box::new),
      Ok(Err(error)) => {
        tracing::warn!(%error, "nobody knows whether something has crashed");
        None
      }
      Err(_) => None,
    }
  }

  async fn forgets(&self, number: &str) {
    let (data, number) = (self.data.clone(), number.to_owned());
    if let Ok(Err(error)) = spawn_blocking(move || crash::forget(&data, &number)).await {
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
    assert_eq!(event["timestamp"], 1_798_634_000.5);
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
