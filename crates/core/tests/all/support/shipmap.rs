use std::env::consts::ARCH;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::{StatusCode, Uri};
use axum::response::Response;
use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use simpleharness_core::update::Source;
use tokio::net::TcpListener;
use tokio::time::sleep;
use tokio_util::task::AbortOnDropHandle;

const APPLICATION: &str = "c47651c8-fd2a-4acd-9c5a-0ae96600a4de";
const PLATFORM: &str = match cfg!(target_os = "macos") {
  true => "macos",
  false => "windows",
};
const PACKAGE: &str = match cfg!(target_os = "macos") {
  true => "zip",
  false => "msi",
};
const OURS: [u8; 32] = [7; 32];
const FOREIGN: [u8; 32] = [8; 32];

#[derive(Clone, Copy, PartialEq)]
pub enum Is {
  Well,
  Broken,
  Nonsense,
  Slow,
}

pub struct Shelf {
  pub is: Is,
  pub newest: Option<&'static str>,
  pub is_signed_by_us: bool,
  pub is_damaged: bool,
  /// In place of the few words that are the package of the others.
  pub package: Option<Vec<u8>>,
  pub is_withdrawn: bool,
  pub history: Vec<(&'static str, &'static str)>,
  /// It is on GitHub, which works whatever Shipmap [`Is`].
  pub versions: Option<String>,
  /// Nobody hears the answer to it until this is something else.
  pub holds: Option<&'static str>,
  asked: Vec<String>,
}

pub struct Shipmap {
  pub address: String,
  shelf: Arc<Mutex<Shelf>>,
  _serves: AbortOnDropHandle<()>,
}

struct Place {
  address: String,
  shelf: Arc<Mutex<Shelf>>,
}

impl Shipmap {
  pub async fn with(newest: Option<&'static str>) -> Self {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let shelf = Arc::new(Mutex::new(Shelf {
      is: Is::Well,
      newest,
      is_signed_by_us: true,
      is_damaged: false,
      package: None,
      is_withdrawn: false,
      history: Vec::new(),
      versions: None,
      holds: None,
      asked: Vec::new(),
    }));
    let place = Place {
      address: address.clone(),
      shelf: shelf.clone(),
    };
    let router = Router::new().fallback(answers).with_state(Arc::new(place));
    let serves = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    Self {
      address,
      shelf,
      _serves: AbortOnDropHandle::new(serves),
    }
  }

  pub fn source(&self, version: &str) -> Source {
    Source::of_a_test(&self.address, &Self::key(), version)
  }

  pub fn key() -> String {
    encoded(SigningKey::from_bytes(&OURS).verifying_key().as_bytes())
  }

  pub fn becomes(&self, change: impl FnOnce(&mut Shelf)) {
    change(&mut self.shelf.lock().unwrap());
  }

  pub fn asked(&self) -> Vec<String> {
    self.shelf.lock().unwrap().asked.clone()
  }

  pub fn checks(&self) -> usize {
    self.asks_for("check")
  }

  pub fn asks_for(&self, what: &str) -> usize {
    self.asked().iter().filter(|asked| asked.starts_with(what)).count()
  }
}

async fn answers(State(place): State<Arc<Place>>, uri: Uri, body: String) -> Response {
  let what = uri.path().rsplit('/').next().unwrap().to_owned();
  place.shelf.lock().unwrap().asked.push(format!("{what} {body}"));
  while place.shelf.lock().unwrap().holds == Some(&*what) {
    sleep(Duration::from_millis(10)).await;
  }
  let (is, answer) = {
    let shelf = place.shelf.lock().unwrap();
    if what == "versions.json" {
      return match shelf.versions.clone() {
        Some(versions) => says(StatusCode::OK, versions),
        None => says(StatusCode::NOT_FOUND, "404: Not Found"),
      };
    }
    (shelf.is, answer(&shelf, &place.address, &what))
  };
  match is {
    Is::Well => {}
    Is::Broken => return says(StatusCode::BAD_GATEWAY, "It is being mended."),
    Is::Nonsense => return says(StatusCode::OK, "<html>Welcome</html>"),
    Is::Slow => sleep(Duration::from_secs(600)).await,
  }
  answer
}

fn answer(shelf: &Shelf, address: &str, what: &str) -> Response {
  let answer = match what {
    "installations" => {
      let channel = json!({"id": id(3), "slug": "stable"});
      let made = json!({"installationId": id(1), "credential": "smi_made-up", "channel": channel});
      return says(StatusCode::CREATED, made.to_string());
    }
    "check" => match shelf.newest {
      Some(version) => offer(shelf, version),
      None => json!({"status": "up_to_date"}),
    },
    "authorize" if shelf.is_withdrawn => json!({"authorized": false, "reason": "release_revoked"}),
    "authorize" => json!({"authorized": true, "downloadUrl": format!("{address}/package")}),
    "package" => {
      let mut package = package(shelf, shelf.newest.unwrap());
      if shelf.is_damaged {
        package[0] ^= 1;
      }
      return says(StatusCode::OK, Body::from(package));
    }
    other => panic!("nobody was to ask for {other}"),
  };
  says(StatusCode::OK, answer.to_string())
}

fn offer(shelf: &Shelf, version: &str) -> Value {
  let package = package(shelf, version);
  let digest: String = Sha256::digest(&package)
    .iter()
    .map(|byte| format!("{byte:02x}"))
    .collect();
  let number = version.rsplit('.').next().unwrap().parse::<u8>().unwrap();
  let release = id(100 + number);
  // Its keys stand in the order of the alphabet, as those who sign and those who read it expect.
  let manifest = format!(
    r#"{{"applicationId":"{APPLICATION}","artifacts":[{{"arch":"{ARCH}","packageType":"{PACKAGE}","platform":"{PLATFORM}","sha256":"{digest}","size":{}}}],"issuedAt":"2026-12-01T09:00:00Z","releaseId":"{release}","schema":"shipmap.manifest.v1","version":"{version}"}}"#,
    package.len()
  );
  let key = SigningKey::from_bytes(if shelf.is_signed_by_us { &OURS } else { &FOREIGN });
  let known: String = Sha256::digest(key.verifying_key().as_bytes())[..16]
    .iter()
    .map(|byte| format!("{byte:02x}"))
    .collect();
  let history: Vec<Value> = shelf
    .history
    .iter()
    .map(|(version, notes)| json!({"version": version, "publishedAt": "2026-12-01T09:00:00Z", "notes": notes}))
    .collect();
  json!({
    "status": "update_available",
    "releaseId": release,
    "rolloutId": null,
    "version": version,
    "manifest": encoded(manifest.as_bytes()),
    "signature": encoded(&key.sign(manifest.as_bytes()).to_bytes()),
    "keyId": known,
    "currentReleaseRevoked": false,
    "notes": format!("What is new in {version}."),
    "publishedAt": "2026-12-01T09:00:00Z",
    "history": history,
    "historyTruncated": false,
  })
}

fn package(shelf: &Shelf, version: &str) -> Vec<u8> {
  let words = || format!("the package of {version}").into_bytes();
  shelf.package.clone().unwrap_or_else(words)
}

fn id(number: u8) -> String {
  format!("00000000-0000-4000-8000-{number:012}")
}

fn encoded(bytes: &[u8]) -> String {
  BASE64_URL_SAFE_NO_PAD.encode(bytes)
}

fn says(status: StatusCode, body: impl Into<Body>) -> Response {
  let answer = Response::builder().status(status);
  answer
    .header("content-type", "application/json")
    .body(body.into())
    .unwrap()
}
