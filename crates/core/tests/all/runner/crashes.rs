use std::fs::{self, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::panic::Location;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderName, StatusCode};
use axum::response::IntoResponse;
use axum::routing::post;
use serde_json::{Value, json};
use simpleharness_core::work::Means;
use simpleharness_core::work::crashes::Reports;
use simpleharness_core::work::room::OfSettings;
use simpleharness_link::crash::{Broke, Crash, find};
use simpleharness_link::fault::{Program, report};
use simpleharness_link::messages::Ask;
use simpleharness_link::settings::{Change, CrashReports};
use tokio::io::AsyncReadExt;
use tokio::net::{TcpListener, TcpSocket};
use tokio::runtime::Runtime;
use tokio::sync::watch;
use tokio::time::timeout;
use tokio_util::task::AbortOnDropHandle;
use url::Url;

use super::means;
use super::near::{Near, asks, near_in, until};
use super::screen::{Screen, soon};
use super::updates::nothing_comes;

#[derive(Clone)]
struct Heard {
  got: Arc<Mutex<Vec<Value>>>,
  /// `None` ends the connection without an answer.
  says: Arc<Mutex<Option<StatusCode>>>,
  answers: watch::Sender<bool>,
}

struct World {
  folder: tempfile::TempDir,
  address: String,
  heard: Heard,
  serves: Mutex<Option<AbortOnDropHandle<()>>>,
  /// It keeps the port, and whoever connects to it is refused.
  away: Mutex<Option<TcpSocket>>,
  server: Runtime,
}

async fn hears(State(heard): State<Heard>, headers: HeaderMap, event: String) -> impl IntoResponse {
  let named: Vec<_> = headers.keys().map(HeaderName::as_str).collect();
  for name in named {
    let usual = [
      "host",
      "accept",
      "accept-encoding",
      "content-type",
      "content-length",
      "x-sentry-auth",
    ];
    assert!(usual.contains(&name), "{name}");
  }
  let who = "Sentry sentry_version=7, sentry_client=simpleharness/1, sentry_key=b4c10ab5152a47f3a4cf0a44124323e2";
  assert_eq!(headers["X-Sentry-Auth"], who);
  heard.got.lock().unwrap().push(serde_json::from_str(&event).unwrap());
  let mut answers = heard.answers.subscribe();
  answers.wait_for(|answers| *answers).await.unwrap();
  let says = *heard.says.lock().unwrap();
  let says = says.expect("the test wants no answer");
  (says, [("Location", "/api/4/store/")])
}

impl World {
  fn new() -> Self {
    let server = Runtime::new().unwrap();
    let heard = Heard {
      got: Arc::default(),
      says: Arc::new(Mutex::new(Some(StatusCode::OK))),
      answers: watch::Sender::new(true),
    };
    let listener = server.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
    let address = format!("http://{}/api/4/store/", listener.local_addr().unwrap());
    let world = Self {
      folder: tempfile::tempdir().unwrap(),
      address,
      heard,
      serves: Mutex::default(),
      away: Mutex::default(),
      server,
    };
    world.serves(listener);
    world
  }

  fn serves(&self, listener: TcpListener) {
    let routes = Router::new()
      .route("/api/4/store/", post(hears))
      .with_state(self.heard.clone());
    let serves = self
      .server
      .spawn(async move { axum::serve(listener, routes).await.unwrap() });
    *self.serves.lock().unwrap() = Some(AbortOnDropHandle::new(serves));
  }

  async fn network_goes(&self) {
    let serves = self.serves.lock().unwrap().take().unwrap();
    serves.abort();
    assert!(serves.await.unwrap_err().is_cancelled());
    let port = Url::parse(&self.address).unwrap().port().unwrap();
    let away = TcpSocket::new_v4().unwrap();
    away.bind(([127, 0, 0, 1], port).into()).unwrap();
    *self.away.lock().unwrap() = Some(away);
  }

  fn network_is_back(&self) {
    let away = self.away.lock().unwrap().take().unwrap();
    let listener = {
      let _in_there = self.server.enter();
      away.listen(16).unwrap()
    };
    self.serves(listener);
  }

  fn data(&self) -> PathBuf {
    self.folder.path().join("data")
  }

  fn breaks(&self) {
    std::fs::create_dir_all(self.data()).unwrap();
    report(&self.data(), Program::Window, Some(Location::caller())).unwrap();
    assert_eq!(find(&self.data()).unwrap().unwrap().broke, Broke::Somewhere);
    self.spoils("broke", json!({ "at": "core/src/work.rs:12" }));
  }

  fn says(&self, status: impl Into<Option<StatusCode>>) {
    *self.heard.says.lock().unwrap() = status.into();
  }

  fn answers(&self, answers: bool) {
    self.heard.answers.send_replace(answers);
  }

  fn file(&self) -> PathBuf {
    self.data().join("crash.json")
  }

  fn spoils(&self, field: &str, value: Value) {
    let mut crash: Value = serde_json::from_slice(&fs::read(self.file()).unwrap()).unwrap();
    crash[field] = value;
    fs::write(self.file(), crash.to_string()).unwrap();
  }

  fn failures(&self) -> Option<u64> {
    let fate = fs::read(self.data().join("crash.fate.json")).ok()?;
    serde_json::from_slice::<Value>(&fate).ok()?["failures"].as_u64()
  }

  /// Windows refuses a file for a moment while somebody removes it.
  fn is_settled(&self) -> bool {
    matches!(find(&self.data()), Ok(None))
  }

  fn got(&self) -> Vec<Value> {
    self.heard.got.lock().unwrap().clone()
  }

  fn runs(&self, test: impl AsyncFnOnce(&Near)) {
    let means = Means {
      reports: Some(Reports::of_a_test(&self.address)),
      ..means(Arc::new(OfSettings))
    };
    near_in(self.folder.path(), means, test);
  }
}

fn send(screen: &Screen, always: bool) -> Ask {
  Ask::SendCrash {
    crash: screen.crash.clone().unwrap(),
    always,
  }
}

fn reports(screen: &Screen) -> CrashReports {
  screen.settings.as_ref().unwrap().general.crash_reports
}

fn event_of(crash: &Crash) -> Value {
  let Broke::At(place) = &crash.broke else { panic!() };
  let begins = "0x140000000";
  let frames = crash.way.iter().rev().map(|place| {
    let address = format!("{:#x}", 0x1_4000_0000 + u64::from(*place));
    json!({ "instruction_addr": address, "image_addr": begins, "in_app": true })
  });
  json!({
    "event_id": crash.number,
    "timestamp": crash.second(),
    "platform": "native",
    "level": "fatal",
    "environment": "production",
    "release": format!("simpleharness@{}", crash.version),
    "tags": { "program": crash.program },
    "fingerprint": [crash.program, "Panic", place],
    "contexts": {
      "os": { "type": "os", "name": crash.system },
      "device": { "type": "device", "arch": crash.arch },
    },
    "exception": { "values": [{
      "type": "Panic",
      "value": place,
      "stacktrace": { "frames": frames.collect::<Vec<_>>() },
    }] },
    "debug_meta": { "images": [{
      "type": "pe",
      "debug_id": crash.build,
      "code_file": format!("{}.exe", crash.program),
      "image_addr": begins,
    }] },
  })
}

fn number(screen: &Screen) -> String {
  screen.crash.as_ref().unwrap().number.clone()
}

#[test]
fn crash_is_sent_only_after_a_yes_and_with_nothing_but_what_was_shown() {
  let world = World::new();
  world.breaks();
  world.runs(async |near| {
    let mut one = Screen::following(near).await;
    let shown = one.crash.clone().unwrap();
    nothing_comes().await;
    assert!(world.got().is_empty());

    one.done(send(&one, false)).await;
    one.until(|one| one.crash.is_none()).await;
    let [event] = &world.got()[..] else { panic!() };
    assert_eq!(*event, event_of(&shown));
    let said = event.to_string();
    let person = std::env::var("USERNAME").unwrap();
    assert!(
      !said.contains(&format!("\\{person}")) && !said.contains(near.folder.to_str().unwrap()),
      "{said}"
    );
    assert_eq!(find(&world.data()).unwrap(), None);
    assert_eq!(one.settings.as_ref().unwrap().general.crash_reports, CrashReports::Ask);
  });
}

#[test]
fn crash_that_nobody_wants_to_send_is_forgotten() {
  let world = World::new();
  world.breaks();
  world.runs(async |near| {
    let mut one = Screen::following(near).await;
    let mut other = Screen::following(near).await;
    one.done(Ask::ForgetCrash(number(&one))).await;
    one.until(|one| one.crash.is_none()).await;
    other.until(|other| other.crash.is_none()).await;
    assert_eq!(find(&world.data()).unwrap(), None);
  });
  assert!(world.got().is_empty());
}

#[test]
fn crash_that_could_not_be_sent_stays() {
  let world = World::new();
  world.breaks();
  world.says(StatusCode::BAD_GATEWAY);
  world.runs(async |near| {
    let mut one = Screen::following(near).await;
    let refusal = one.refused(send(&one, true)).await;
    assert_eq!(refusal.told.key, "crash.not_sent");
    assert_eq!(one.settings.as_ref().unwrap().general.crash_reports, CrashReports::Ask);
    world.says(StatusCode::OK);
    one.done(send(&one, true)).await;
    one
      .until(|one| one.settings.as_ref().unwrap().general.crash_reports == CrashReports::Always)
      .await;
  });
  assert_eq!(world.got().len(), 2);
}

#[test]
fn crash_is_sent_by_itself_with_always_and_never_with_never() {
  let world = World::new();
  world.runs(async |near| {
    let one = Screen::following(near).await;
    one.change(Change::CrashReports(CrashReports::Always)).await;
    // The window broke while the runner went on.
    world.breaks();
    let mut other = Screen::following(near).await;
    assert!(other.crash.is_none());
    until(|| world.got().len() == 1).await;
    until(|| world.is_settled()).await;

    other.change(Change::CrashReports(CrashReports::Never)).await;
    world.breaks();
    other = Screen::following(near).await;
    assert!(other.crash.is_none());
    assert_eq!(find(&world.data()).unwrap(), None);
  });
  assert_eq!(world.got().len(), 1);
}

#[test]
fn crash_that_is_being_sent_keeps_no_runner_and_is_still_there_afterwards() {
  let mut world = World::new();
  let silent = world.server.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
  world.address = format!("http://{}/api/4/store/", silent.local_addr().unwrap());
  world.runs(async |near| {
    let one = Screen::following(near).await;
    one.change(Change::CrashReports(CrashReports::Always)).await;
    world.breaks();
    let _other = Screen::following(near).await;
    let (mut sends, _) = soon(silent.accept()).await.unwrap();
    near.work.close().await;
    // It is let go of long before it would give up by itself.
    let ends = timeout(Duration::from_secs(10), sends.read_to_end(&mut Vec::new())).await;
    assert!(ends.is_ok());
  });
  assert!(find(&world.data()).unwrap().is_some());
}

#[test]
fn crash_with_words_of_a_person_is_neither_shown_nor_sent() {
  let world = World::new();
  world.breaks();
  world.spoils("system", json!("Windows 11, 26300, the PC of Jane"));
  world.runs(async |near| {
    let one = Screen::following(near).await;
    assert!(one.crash.is_none());
    one.change(Change::CrashReports(CrashReports::Always)).await;
    Screen::following(near).await;
    nothing_comes().await;
  });
  assert!(world.got().is_empty());
}

#[test]
fn place_that_is_not_in_our_code_is_neither_shown_nor_sent() {
  let world = World::new();
  world.breaks();
  world.spoils("broke", json!({ "at": "Jane/Payroll/bonus.rs:7" }));
  world.runs(async |near| {
    let one = Screen::following(near).await;
    assert_eq!(one.crash.as_ref().unwrap().broke, Broke::Somewhere);
    one.change(Change::CrashReports(CrashReports::Always)).await;
    until(|| world.got().len() == 1).await;
  });
  let sent = world.got()[0].to_string();
  assert!(!sent.contains("Jane") && !sent.contains("bonus"), "{sent}");
}

#[test]
fn window_opens_beside_a_crash_file_that_is_too_large_for_it() {
  let world = World::new();
  world.breaks();
  world.spoils("system", json!("a".repeat(65 * 1024 * 1024)));
  world.runs(async |near| {
    let one = Screen::following(near).await;
    assert!(one.chats.is_some() && one.crash.is_none());
  });
}

#[test]
fn yes_to_one_crash_sends_no_other_with_the_same_number() {
  let world = World::new();
  world.breaks();
  world.runs(async |near| {
    let one = Screen::following(near).await;
    world.spoils("system", json!("Windows 10, 19045"));
    let mut other = Screen::following(near).await;
    one.done(send(&one, false)).await;
    assert!(world.got().is_empty());

    other.done(send(&other, false)).await;
    other.until(|other| other.crash.is_none()).await;
    assert_eq!(world.got()[0]["contexts"]["os"]["name"], "Windows 10, 19045");
  });
  assert_eq!(world.got().len(), 1);
}

#[test]
fn never_that_is_chosen_while_a_crash_is_on_its_way_stays() {
  let world = World::new();
  world.breaks();
  world.answers(false);
  world.runs(async |near| {
    let one = Screen::following(near).await;
    let sent = asks(&one, send(&one, true));
    until(|| world.got().len() == 1).await;
    // Neither another window nor a choice waits for the server.
    let mut other = Screen::following(near).await;
    other.change(Change::CrashReports(CrashReports::Never)).await;
    assert!(sent.waits());

    world.answers(true);
    sent.reply().await.unwrap();
    other.until(|other| reports(other) == CrashReports::Never).await;
    nothing_comes().await;
    assert_eq!(reports(&Screen::following(near).await), CrashReports::Never);
    world.breaks();
    Screen::following(near).await;
    assert_eq!(find(&world.data()).unwrap(), None);
  });
  assert_eq!(world.got().len(), 1);
}

#[test]
fn crash_that_two_windows_send_goes_out_once() {
  for (says, is_sent) in [(StatusCode::OK, true), (StatusCode::BAD_GATEWAY, false)] {
    let world = World::new();
    world.breaks();
    world.answers(false);
    world.says(says);
    world.runs(async |near| {
      let one = Screen::following(near).await;
      let mut other = Screen::following(near).await;
      let first = asks(&one, send(&one, false));
      until(|| world.got().len() == 1).await;
      let second = asks(&other, send(&other, true));
      nothing_comes().await;
      assert!(first.waits() && second.waits());

      world.answers(true);
      assert_eq!(first.reply().await.is_ok(), is_sent);
      assert_eq!(second.reply().await.is_ok(), is_sent);
      if is_sent {
        other.until(|other| reports(other) == CrashReports::Always).await;
      }
      assert_eq!(find(&world.data()).unwrap().is_none(), is_sent);
    });
    assert_eq!(world.got().len(), 1);
  }
}

#[test]
fn crash_is_sent_once_also_if_its_window_goes_meanwhile() {
  let world = World::new();
  world.breaks();
  world.answers(false);
  world.runs(async |near| {
    let one = Screen::following(near).await;
    let sent = asks(&one, send(&one, false));
    until(|| world.got().len() == 1).await;
    drop((sent, one));
    world.answers(true);
    until(|| world.is_settled()).await;
    assert!(Screen::following(near).await.crash.is_none());
  });
  assert_eq!(world.got().len(), 1);
}

#[test]
fn crash_on_its_way_by_itself_is_not_asked_about() {
  let world = World::new();
  world.breaks();
  world.answers(false);
  world.runs(async |near| {
    let one = Screen::following(near).await;
    one.change(Change::CrashReports(CrashReports::Always)).await;
    until(|| world.got().len() == 1).await;
    one.change(Change::CrashReports(CrashReports::Ask)).await;
    let mut other = Screen::following(near).await;
    assert!(other.crash.is_none());

    world.says(StatusCode::BAD_GATEWAY);
    world.answers(true);
    until(|| world.is_settled()).await;
    nothing_comes().await;
    other = Screen::following(near).await;
    assert!(other.crash.is_none());
  });
  assert_eq!(world.got().len(), 1);
}

#[test]
fn never_takes_back_a_crash_that_is_on_its_way_by_itself() {
  let world = World::new();
  world.breaks();
  world.answers(false);
  world.runs(async |near| {
    let one = Screen::following(near).await;
    one.change(Change::CrashReports(CrashReports::Always)).await;
    until(|| world.got().len() == 1).await;
    one.change(Change::CrashReports(CrashReports::Never)).await;
    until(|| world.is_settled()).await;
    one.change(Change::CrashReports(CrashReports::Always)).await;
    world.breaks();
    Screen::following(near).await;
    // The server still holds the first one, and the next does not wait for it.
    until(|| world.got().len() == 2).await;
    world.answers(true);
  });
  let got = world.got();
  assert_ne!(got[0]["event_id"], got[1]["event_id"]);
}

#[test]
fn crash_that_may_have_arrived_is_not_sent_by_itself_again() {
  let answers = [
    None,
    Some(StatusCode::FOUND),
    Some(StatusCode::FORBIDDEN),
    Some(StatusCode::TOO_MANY_REQUESTS),
    Some(StatusCode::BAD_GATEWAY),
  ];
  for says in answers {
    let world = World::new();
    world.breaks();
    world.says(says);
    world.runs(async |near| {
      let one = Screen::following(near).await;
      one.change(Change::CrashReports(CrashReports::Always)).await;
      until(|| world.is_settled()).await;
    });
    world.runs(async |near| {
      Screen::following(near).await;
      nothing_comes().await;
    });
    assert_eq!(world.got().len(), 1, "{says:?}");
  }
}

#[test]
fn crash_is_not_sent_by_itself_again_after_the_runner_has_ended_meanwhile() {
  let world = World::new();
  world.breaks();
  world.answers(false);
  world.runs(async |near| {
    let one = Screen::following(near).await;
    one.change(Change::CrashReports(CrashReports::Always)).await;
    until(|| world.got().len() == 1).await;
  });
  world.answers(true);
  world.runs(async |near| {
    Screen::following(near).await;
    until(|| world.is_settled()).await;
  });
  assert_eq!(world.got().len(), 1);
}

#[test]
fn crash_that_may_have_arrived_goes_out_again_only_if_the_person_sends_it() {
  let world = World::new();
  world.breaks();
  world.says(None);
  world.runs(async |near| {
    let one = Screen::following(near).await;
    for _ in 0..2 {
      one.refused(send(&one, false)).await;
    }
    assert_eq!(world.got().len(), 2);
    one.change(Change::CrashReports(CrashReports::Always)).await;
    until(|| world.is_settled()).await;
  });
  assert_eq!(world.got().len(), 2);
}

#[test]
fn crash_that_may_have_arrived_stays_so_after_a_try_without_a_network() {
  async fn is_sent_in_vain(world: &World, near: &Near) {
    let one = Screen::following(near).await;
    world.says(None);
    one.refused(send(&one, false)).await;
    assert_eq!(world.got().len(), 1);
    world.network_goes().await;
    one.refused(send(&one, false)).await;
  }

  async fn always_is_chosen(near: &Near) {
    let one = Screen::following(near).await;
    assert!(one.crash.is_some());
    one.change(Change::CrashReports(CrashReports::Always)).await;
  }

  async fn network_is_back(world: &World, near: &Near) {
    world.says(StatusCode::OK);
    world.network_is_back();
    Screen::following(near).await;
    until(|| world.is_settled()).await;
    nothing_comes().await;
    assert_eq!(world.got().len(), 1);

    // With this the one before was not sent for the reason that is meant.
    world.breaks();
    Screen::following(near).await;
    until(|| world.got().len() == 2).await;
  }

  let world = World::new();
  world.breaks();
  world.runs(async |near| {
    is_sent_in_vain(&world, near).await;
    always_is_chosen(near).await;
    network_is_back(&world, near).await;
  });

  let world = World::new();
  world.breaks();
  world.runs(async |near| is_sent_in_vain(&world, near).await);
  world.runs(async |near| {
    always_is_chosen(near).await;
    network_is_back(&world, near).await;
  });

  let world = World::new();
  world.breaks();
  world.runs(async |near| {
    is_sent_in_vain(&world, near).await;
    always_is_chosen(near).await;
  });
  world.runs(async |near| network_is_back(&world, near).await);
}

#[test]
fn crash_that_does_not_arrive_is_sent_by_itself_five_times_at_most() {
  let mut world = World::new();
  world.breaks();
  let there = world.address.clone();
  let nobody = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
  world.address = format!("http://{}/", nobody.local_addr().unwrap());
  drop(nobody);
  world.runs(async |near| {
    let one = Screen::following(near).await;
    one.change(Change::CrashReports(CrashReports::Always)).await;
    until(|| world.failures() == Some(1)).await;
  });
  for tries in 2..=5 {
    assert!(find(&world.data()).unwrap().is_some());
    world.runs(async |near| {
      Screen::following(near).await;
      until(|| world.failures() == Some(tries)).await;
      until(|| world.is_settled() == (tries == 5)).await;
    });
  }
  assert_eq!(find(&world.data()).unwrap(), None);
  world.address = there;
  world.runs(async |near| {
    Screen::following(near).await;
    nothing_comes().await;
  });
  assert!(world.got().is_empty());
}

#[test]
fn crash_that_did_not_arrive_is_sent_by_itself_with_the_next_window() {
  let mut world = World::new();
  world.breaks();
  let there = std::mem::replace(&mut world.address, "http://127.0.0.1:1/".into());
  world.runs(async |near| {
    let one = Screen::following(near).await;
    one.refused(send(&one, false)).await;
    one.change(Change::CrashReports(CrashReports::Always)).await;
    until(|| world.failures() == Some(2)).await;
  });
  world.address = there;
  world.runs(async |near| {
    Screen::following(near).await;
    until(|| world.got().len() == 1).await;
  });
}

#[test]
fn crash_that_was_sent_is_not_sent_again_if_its_file_cannot_be_removed() {
  const OTHERS_ONLY_READ: u32 = 1;
  let world = World::new();
  world.breaks();
  let held = OpenOptions::new()
    .read(true)
    .share_mode(OTHERS_ONLY_READ)
    .open(world.file())
    .unwrap();
  world.runs(async |near| {
    let mut one = Screen::following(near).await;
    one.done(send(&one, true)).await;
    one.until(|one| one.crash.is_none()).await;
    assert!(Screen::following(near).await.crash.is_none());
  });
  assert!(world.file().exists());
  world.runs(async |near| {
    Screen::following(near).await;
    nothing_comes().await;
  });
  drop(held);
  assert_eq!(world.got().len(), 1);
}
