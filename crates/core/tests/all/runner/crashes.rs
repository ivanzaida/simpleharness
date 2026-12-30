use std::panic::Location;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use serde_json::Value;
use simpleharness_core::work::Means;
use simpleharness_core::work::crashes::Reports;
use simpleharness_core::work::room::OfSettings;
use simpleharness_link::crash::find;
use simpleharness_link::fault::{Program, report};
use simpleharness_link::messages::Ask;
use simpleharness_link::settings::{Change, CrashReports};
use tokio::io::AsyncReadExt;
use tokio::net::TcpListener;
use tokio::runtime::Runtime;
use tokio::time::timeout;
use tokio_util::task::AbortOnDropHandle;

use super::means;
use super::near::{Near, near_in, until};
use super::screen::{Screen, soon};
use super::updates::nothing_comes;

#[derive(Clone)]
struct Heard {
  got: Arc<Mutex<Vec<Value>>>,
  says: Arc<Mutex<StatusCode>>,
}

struct World {
  folder: tempfile::TempDir,
  address: String,
  heard: Heard,
  _serves: AbortOnDropHandle<()>,
  _server: Runtime,
}

async fn hears(State(heard): State<Heard>, headers: HeaderMap, event: String) -> StatusCode {
  assert!(headers["X-Sentry-Auth"].to_str().unwrap().contains("sentry_key="));
  let says = *heard.says.lock().unwrap();
  if says.is_success() {
    heard.got.lock().unwrap().push(serde_json::from_str(&event).unwrap());
  }
  says
}

impl World {
  fn new() -> Self {
    let server = Runtime::new().unwrap();
    let heard = Heard {
      got: Arc::default(),
      says: Arc::new(Mutex::new(StatusCode::OK)),
    };
    let listener = server.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
    let address = format!("http://{}/api/4/store/", listener.local_addr().unwrap());
    let routes = Router::new()
      .route("/api/4/store/", post(hears))
      .with_state(heard.clone());
    let serves = server.spawn(async move { axum::serve(listener, routes).await.unwrap() });
    Self {
      folder: tempfile::tempdir().unwrap(),
      address,
      heard,
      _serves: AbortOnDropHandle::new(serves),
      _server: server,
    }
  }

  fn data(&self) -> PathBuf {
    self.folder.path().join("data")
  }

  fn breaks(&self) {
    std::fs::create_dir_all(self.data()).unwrap();
    report(&self.data(), Program::Window, Some(Location::caller())).unwrap();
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

    let ask = Ask::SendCrash {
      number: shown.number.clone(),
      always: false,
    };
    one.done(ask).await;
    one.until(|one| one.crash.is_none()).await;
    let [event] = &world.got()[..] else { panic!() };
    assert_eq!(event["event_id"], *shown.number);
    assert_eq!(event["release"], format!("simpleharness@{}", shown.version));
    let frames = &event["exception"]["values"][0]["stacktrace"]["frames"];
    assert_eq!(frames.as_array().unwrap().len(), shown.way.len());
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
  *world.heard.says.lock().unwrap() = StatusCode::BAD_GATEWAY;
  world.runs(async |near| {
    let mut one = Screen::following(near).await;
    let send = |number| Ask::SendCrash { number, always: true };
    let refusal = one.refused(send(number(&one))).await;
    assert_eq!(refusal.told.key, "crash.not_sent");
    assert_eq!(one.settings.as_ref().unwrap().general.crash_reports, CrashReports::Ask);
    *world.heard.says.lock().unwrap() = StatusCode::OK;
    one.done(send(number(&one))).await;
    one
      .until(|one| one.settings.as_ref().unwrap().general.crash_reports == CrashReports::Always)
      .await;
  });
  assert_eq!(world.got().len(), 1);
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
    until(|| find(&world.data()).unwrap().is_none()).await;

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
  let silent = world._server.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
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
