//! Signing in to an MCP server. The server and the one that gives out the tokens are small ones on this computer, and the
//! test plays the browser.

use std::collections::HashMap;
use std::fmt::{self, Write};
use std::io;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use base64::Engine;
use base64::prelude::{BASE64_STANDARD, BASE64_URL_SAFE_NO_PAD};
use futures_util::future::join_all;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use simpleharness_core::agent::Browser;
use simpleharness_core::keys::Keys;
use simpleharness_core::mcp::{Client, SignIn, SignInError};
use simpleharness_core::secret::Secret;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{Notify, mpsc};
use tokio::time::{sleep, timeout};
use tokio_util::task::AbortOnDropHandle;
use tracing::field::{Field, Visit};
use tracing::span;
use url::{Url, form_urlencoded};

use crate::support::keys::MemoryKeys;
use crate::support::model::serve;
use crate::support::{Nobody, passes_with};

const SOON: Duration = Duration::from_secs(30);

type Fields = HashMap<String, String>;

/// An MCP server and the server that gives out its tokens.
pub struct World {
  mcp: String,
  pub provider: String,
  pub shared: Arc<Shared>,
  keys: Arc<MemoryKeys>,
  _servers: [AbortOnDropHandle<()>; 2],
}

#[derive(Default)]
pub struct Shared {
  script: Mutex<Script>,
  /// A request for a token came while they are held, and may go on.
  pub came: Notify,
  pub go: Notify,
}

#[derive(Default)]
pub struct Script {
  /// The documents of both servers by their address.
  pages: HashMap<String, Value>,
  /// What the browser is sent back with, on top of or in place of the usual.
  answer: Vec<(&'static str, String)>,
  /// `expires_in` of the next tokens.
  pub lasts: Value,
  pub no_refresh: bool,
  pub hold: bool,
  /// What the server says in place of a token.
  pub instead: Option<(u16, Value)>,

  registered: Vec<Value>,
  asked: Vec<Fields>,
  /// Codes and refresh tokens that are still good, with the request they came from.
  good: HashMap<String, Fields>,
  given: usize,
  exchanged: usize,
  pub renewed: usize,
  /// The `Authorization` headers of all requests for tokens.
  headers: Vec<Option<String>>,
  pub revoked: Vec<String>,
}

impl World {
  pub async fn new() -> Self {
    let shared = Arc::new(Shared::default());
    let mcp = Router::new().fallback(page).with_state(shared.clone());
    let provider = Router::new()
      .route("/register", post(register))
      .route("/authorize", get(authorize))
      .route("/token", post(token))
      .route("/revoke", post(revoke))
      .fallback(page)
      .with_state(shared.clone());
    let (mcp, first) = serve(mcp).await;
    let (provider, second) = serve(provider).await;
    let world = Self {
      mcp,
      provider,
      shared,
      keys: Arc::default(),
      _servers: [first, second],
    };
    let resource = json!({
      "resource": world.server(), "authorization_servers": [world.provider], "scopes_supported": ["all"],
    });
    world.script().lasts = json!(3600);
    world.pages(|pages| {
      let address = format!("{}/.well-known/oauth-protected-resource/mcp", world.mcp);
      pages.insert(address, resource);
      pages.insert(world.metadata_address(), world.metadata());
    });
    world
  }

  pub fn script(&self) -> MutexGuard<'_, Script> {
    self.shared.script.lock().unwrap()
  }

  pub fn server(&self) -> String {
    format!("{}/mcp", self.mcp)
  }

  fn metadata_address(&self) -> String {
    format!("{}/.well-known/oauth-authorization-server", self.provider)
  }

  fn metadata(&self) -> Value {
    let at = |path: &str| format!("{}/{path}", self.provider);
    json!({
      "issuer": self.provider,
      "authorization_endpoint": at("authorize"),
      "token_endpoint": at("token"),
      "registration_endpoint": at("register"),
      "revocation_endpoint": at("revoke"),
      "code_challenge_methods_supported": ["S256"],
      "scopes_supported": ["all", "offline_access"],
    })
  }

  /// Changes one thing in what the server says about itself.
  pub fn set(&self, field: &str, value: Value) {
    let address = self.metadata_address();
    self.pages(|pages| pages.get_mut(&address).unwrap()[field] = value);
  }

  fn pages(&self, change: impl FnOnce(&mut HashMap<String, Value>)) {
    change(&mut self.script().pages);
  }

  fn sign_in(&self) -> SignIn {
    self.sign_in_as(None)
  }

  fn sign_in_as(&self, client: Option<Client>) -> SignIn {
    SignIn::new(Url::parse(&self.server()).unwrap(), client, self.keys.clone())
  }

  /// All that is in the store of keys.
  fn kept(&self) -> String {
    let names = self.keys.names();
    let kept = names.iter().map(|name| self.keys.read(name).unwrap().unwrap());
    kept.map(|secret| secret.reveal().to_owned()).collect()
  }
}

/// A store of keys in which one thing does not work.
struct BrokenKeys(Arc<MemoryKeys>, Mutex<&'static str>);

impl BrokenKeys {
  fn new(world: &World) -> Self {
    Self(world.keys.clone(), Mutex::default())
  }

  fn breaks(&self, what: &'static str) {
    *self.1.lock().unwrap() = what;
  }

  fn check(&self, what: &str) -> io::Result<()> {
    match *self.1.lock().unwrap() == what {
      true => Err(io::Error::other(format!("no {what} today"))),
      false => Ok(()),
    }
  }
}

impl Keys for BrokenKeys {
  fn read(&self, name: &str) -> io::Result<Option<Secret>> {
    self.check("read")?;
    self.0.read(name)
  }

  fn write(&self, name: &str, secret: &Secret) -> io::Result<()> {
    self.check("write")?;
    self.0.write(name, secret)
  }

  fn remove(&self, name: &str) -> io::Result<()> {
    self.check("remove")?;
    self.0.remove(name)
  }
}

async fn page(State(shared): State<Arc<Shared>>, headers: HeaderMap, uri: Uri) -> Response {
  if uri.path() == "/mcp" {
    return StatusCode::UNAUTHORIZED.into_response();
  }
  let host = headers[header::HOST].to_str().unwrap();
  let page = shared
    .script
    .lock()
    .unwrap()
    .pages
    .get(&format!("http://{host}{}", uri.path()))
    .cloned();
  page.map_or(StatusCode::NOT_FOUND.into_response(), |page| json(200, &page))
}

async fn register(State(shared): State<Arc<Shared>>, body: Bytes) -> Response {
  let wanted: Value = serde_json::from_slice(&body).unwrap();
  let answer = json!({"client_id": "registered", "redirect_uris": wanted["redirect_uris"]});
  shared.script.lock().unwrap().registered.push(wanted);
  json(201, &answer)
}

async fn authorize(State(shared): State<Arc<Shared>>, uri: Uri) -> Redirect {
  let asked = fields(uri.query().unwrap().as_bytes());
  let mut script = shared.script.lock().unwrap();
  let code = format!("code-{}", script.asked.len() + 1);
  let mut back = Url::parse(&asked["redirect_uri"]).unwrap();
  let mut answer = vec![("code", code.clone()), ("state", asked["state"].clone())];
  if !script.answer.is_empty() {
    answer = vec![("state", asked["state"].clone())];
    answer.extend(script.answer.clone());
  }
  back.query_pairs_mut().extend_pairs(answer);
  script.good.insert(code, asked.clone());
  script.asked.push(asked);
  Redirect::to(back.as_str())
}

/// Takes each code and each refresh token once, like a careful server.
async fn token(State(shared): State<Arc<Shared>>, headers: HeaderMap, body: Bytes) -> Response {
  let form = fields(&body);
  let hold = shared.script.lock().unwrap().hold;
  if hold {
    shared.came.notify_one();
    shared.go.notified().await;
  }
  let mut script = shared.script.lock().unwrap();
  let given = headers.get(header::AUTHORIZATION);
  script.headers.push(given.map(|value| value.to_str().unwrap().into()));
  let renews = form["grant_type"] == "refresh_token";
  match renews {
    true => script.renewed += 1,
    false => script.exchanged += 1,
  }
  if let Some((status, instead)) = script.instead.clone() {
    return json(status, &instead);
  }
  let proof = if renews { &form["refresh_token"] } else { &form["code"] };
  let asked = script.good.remove(proof).filter(|asked| {
    let verifier = || BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(&form["code_verifier"]));
    let same = |name: &str| form.get(name) == asked.get(name);
    let client = given.is_some() || same("client_id");
    let first =
      || same("redirect_uri") && asked["code_challenge_method"] == "S256" && asked["code_challenge"] == verifier();
    client && same("resource") && (renews || first())
  });
  let Some(asked) = asked else {
    let error = json!({"error": "invalid_grant", "error_description": "It is not good any more."});
    return json(400, &error);
  };
  script.given += 1;
  let mut answer = json!({"access_token": format!("access-{}", script.given), "token_type": "Bearer"});
  if !script.lasts.is_null() {
    answer["expires_in"] = script.lasts.clone();
  }
  if !script.no_refresh {
    let refresh = format!("refresh-{}", script.given);
    answer["refresh_token"] = json!(refresh);
    script.good.insert(refresh, asked);
  }
  json(200, &answer)
}

async fn revoke(State(shared): State<Arc<Shared>>, body: Bytes) {
  let token = fields(&body).remove("token").unwrap();
  shared.script.lock().unwrap().revoked.push(token);
}

fn fields(form: &[u8]) -> Fields {
  form_urlencoded::parse(form).into_owned().collect()
}

fn json(status: u16, value: &Value) -> Response {
  let status = StatusCode::from_u16(status).unwrap();
  let body = if value.is_null() {
    String::new()
  } else {
    // No text in Rust can have half an emoji in it.
    value.to_string().replace("<half>", "\\ud83d")
  };
  (status, [(header::CONTENT_TYPE, "application/json")], body).into_response()
}

/// A browser that is given an address, and what it shows in the end.
pub async fn browse(address: Url) -> (u16, String) {
  let client = reqwest::Client::builder().no_proxy().build().unwrap();
  let page = client.get(address).send().await.unwrap();
  (page.status().as_u16(), page.text().await.unwrap())
}

/// Lets the server give a code, but keeps the request with which the browser would bring it.
async fn right_request(shown: Url) -> (TcpStream, String) {
  let client = reqwest::Client::builder()
    .no_proxy()
    .redirect(reqwest::redirect::Policy::none());
  let sent = client.build().unwrap().get(shown).send().await.unwrap();
  let back = Url::parse(sent.headers()[header::LOCATION].to_str().unwrap()).unwrap();
  let stream = TcpStream::connect(("127.0.0.1", back.port().unwrap())).await.unwrap();
  let line = format!("GET {}?{} HTTP/1.1\r\n", back.path(), back.query().unwrap());
  (stream, line)
}

/// A browser that opens, and the addresses it was given.
pub fn opens() -> (Browser, mpsc::UnboundedReceiver<Url>) {
  let (show, shown) = mpsc::unbounded_channel();
  let show = move |address: &str| show.send(Url::parse(address).unwrap()).map_err(io::Error::other);
  (Browser::new(show), shown)
}

/// Begins a sign-in, does this with the address once it is shown, and waits for both.
async fn signing_in<T>(
  sign_in: &SignIn,
  challenge: Option<&str>,
  person: impl AsyncFnOnce(Url) -> T,
) -> (Result<(), SignInError>, Option<T>) {
  let (browser, mut shown) = opens();
  let begun = async move { sign_in.begin(challenge, &browser).await };
  let person = async {
    match shown.recv().await {
      Some(address) => Some(person(address).await),
      None => None,
    }
  };
  timeout(SOON, async { tokio::join!(begun, person) })
    .await
    .expect("it ends")
}

pub async fn signed_in(sign_in: &SignIn) {
  signing_in(sign_in, None, browse).await.0.unwrap();
}

/// Signs in, and has the server refuse the token before its time.
async fn signed_in_and_refused(sign_in: &SignIn) {
  signed_in(sign_in).await;
  let token = sign_in.token().await.unwrap();
  sign_in.refused(&token).await.unwrap();
}

fn parameters(address: &Url) -> Fields {
  address.query_pairs().into_owned().collect()
}

/// The address the answer is to go to, with this in it.
fn callback(shown: &Url, query: &[(&str, &str)]) -> Url {
  let mut address = Url::parse(&parameters(shown)["redirect_uri"]).unwrap();
  address.query_pairs_mut().extend_pairs(query);
  address
}

async fn is_open(address: &Url) -> bool {
  let port = address.port().unwrap();
  TcpStream::connect(("127.0.0.1", port)).await.is_ok()
}

#[track_caller]
fn sentence<T: fmt::Debug>(result: Result<T, SignInError>) -> String {
  match result {
    Err(SignInError::Failed(sentence)) => sentence,
    other => panic!("it was to fail: {other:?}"),
  }
}

fn client(secret: Option<&str>) -> Client {
  Client {
    id: "my client".into(),
    secret: secret.map(Into::into),
    scopes: vec!["mine".into()],
  }
}

#[tokio::test]
async fn sign_in_registers_and_gets_a_token_in_the_browser() {
  let world = World::new().await;
  let sign_in = Arc::new(world.sign_in());
  assert!(matches!(sign_in.token().await, Err(SignInError::Needed)));

  // The challenge says where to look, and what is wanted.
  let moved = format!("{}/elsewhere", world.mcp);
  world.pages(|pages| {
    let page = pages.remove(&format!("{}/.well-known/oauth-protected-resource/mcp", world.mcp));
    pages.insert(moved.clone(), page.unwrap());
  });
  let challenge = format!("Bearer resource_metadata=\"{moved}\", scope=\"read write\"");
  let (browser, mut shown) = opens();
  // In a task of its own, as the runner does it.
  let begun = sign_in.clone();
  let begun = tokio::spawn(async move { begun.begin(Some(&challenge), &browser).await });
  let address = timeout(SOON, shown.recv()).await.unwrap().unwrap();
  let (status, page) = browse(address.clone()).await;
  timeout(SOON, begun).await.unwrap().unwrap().unwrap();
  assert_eq!(status, 200);
  assert!(page.contains("You are signed in"), "{page}");
  assert!(page.contains("You can close this window"), "{page}");

  let asked = parameters(&address);
  assert_eq!(asked["response_type"], "code");
  assert_eq!(asked["client_id"], "registered");
  assert_eq!(asked["code_challenge_method"], "S256");
  assert_eq!(asked["resource"], world.server());
  assert_eq!(asked["scope"], "read write offline_access");
  assert_eq!(asked["prompt"], "consent");
  assert!(asked["redirect_uri"].starts_with("http://127.0.0.1:"));
  let registered = world.script().registered.clone();
  assert_eq!(registered.len(), 1);
  assert_eq!(registered[0]["redirect_uris"], json!([asked["redirect_uri"]]));
  assert_eq!(registered[0]["application_type"], "native");

  assert_eq!(sign_in.token().await.unwrap().reveal(), "access-1");
  // Whoever starts anew is still signed in, and asks nobody.
  assert_eq!(world.sign_in().token().await.unwrap().reveal(), "access-1");
  assert_eq!(world.script().exchanged, 1);
  assert_eq!(world.script().renewed, 0);
  let names = world.keys.names();
  assert_eq!(names.len(), 1);
  assert!(names[0].starts_with(&format!("mcp/{} ", world.server())), "{names:?}");
  assert!(!is_open(&callback(&address, &[])).await);

  // Another server or another client has nothing of it.
  let other = Url::parse(&format!("{}/other", world.mcp)).unwrap();
  let other = SignIn::new(other, None, world.keys.clone());
  assert!(matches!(other.token().await, Err(SignInError::Needed)));
  let other = world.sign_in_as(Some(client(None)));
  assert!(matches!(other.token().await, Err(SignInError::Needed)));
}

/// Whoever is there could read all that is asked, and answer it with a provider of its own.
#[tokio::test]
async fn sign_in_to_a_server_on_this_computer_goes_past_a_proxy() {
  let asked = Arc::<Mutex<Vec<String>>>::default();
  let heard = asked.clone();
  let router = Router::new().fallback(async move |uri: Uri| {
    heard.lock().unwrap().push(uri.to_string());
    StatusCode::BAD_GATEWAY
  });
  let (proxy, _server) = serve(router).await;
  for variable in ["HTTP_PROXY", "ALL_PROXY"] {
    let test = "sign_in::sign_in_registers_and_gets_a_token_in_the_browser";
    passes_with(test, variable, &proxy).await;
  }
  assert_eq!(*asked.lock().unwrap(), [""; 0]);

  let test = "sign_in::sign_in_helper_that_looks_for_a_provider_elsewhere";
  passes_with(test, "HTTP_PROXY", &proxy).await;
  let asked = asked.lock().unwrap();
  let to_the_provider = |address: &String| address.starts_with("http://provider.example/.well-known/");
  assert!(!asked.is_empty() && asked.iter().all(to_the_provider), "{asked:?}");
}

/// Not a test by itself: the provider is on the web, where only the proxy leads, and that answers with a 502.
#[tokio::test]
#[ignore = "started by another test, with a proxy"]
async fn sign_in_helper_that_looks_for_a_provider_elsewhere() {
  let world = World::new().await;
  let resource = json!({"resource": world.server(), "authorization_servers": ["http://provider.example"]});
  world.pages(|pages| {
    let address = format!("{}/.well-known/oauth-protected-resource/mcp", world.mcp);
    pages.insert(address, resource);
  });
  let nobody = async |address: Url| panic!("the person was sent to {address}");
  let sentence = sentence(signing_in(&world.sign_in(), None, nobody).await.0);
  assert!(sentence.contains("provider.example cannot be asked"), "{sentence}");
  assert!(sentence.contains("502"), "{sentence}");
}

/// Some servers send everybody on who leaves out a slash at the end.
#[tokio::test]
async fn sign_in_registers_where_it_is_sent_on_this_computer() {
  let world = World::new().await;
  let here = format!("{}/register", world.provider);
  for (to, works) in [(here.as_str(), true), ("http://provider.example/register", false)] {
    let to = to.to_owned();
    let away = Router::new().route("/register", post(async move || Redirect::temporary(&to)));
    let (away, _server) = serve(away).await;
    world.set("registration_endpoint", json!(format!("{away}/register")));
    let (done, _) = signing_in(&world.sign_in(), None, browse).await;
    match works {
      true => done.unwrap(),
      false => assert!(sentence(done).contains("307")),
    }
    assert_eq!(world.script().registered.len(), 1);
  }
}

/// No challenge, and a provider that is a tenant of a bigger one and knows only OpenID Connect.
#[tokio::test]
async fn sign_in_finds_the_provider_without_a_challenge() {
  let world = World::new().await;
  let issuer = format!("{}/tenant", world.provider);
  let mut metadata = world.metadata();
  metadata["issuer"] = json!(issuer);
  let resource = json!({"resource": world.mcp, "authorization_servers": [issuer]});
  world.pages(|pages| {
    *pages = HashMap::from([
      (format!("{}/.well-known/oauth-protected-resource", world.mcp), resource),
      (format!("{issuer}/.well-known/openid-configuration"), metadata),
    ]);
  });
  let sign_in = world.sign_in();
  let (done, asked) = signing_in(&sign_in, None, async |address| {
    browse(address.clone()).await;
    parameters(&address)
  })
  .await;
  done.unwrap();
  let asked = asked.unwrap();
  assert_eq!(asked["resource"], world.mcp);
  // Nobody said what there is to ask for.
  assert!(!asked.contains_key("scope"));
  assert_eq!(sign_in.token().await.unwrap().reveal(), "access-1");
}

#[tokio::test]
async fn sign_in_uses_the_client_of_the_person() {
  let world = World::new().await;
  world.keys.write("mcp/secret", &Secret::new("hush: 1")).unwrap();
  let sign_in = world.sign_in_as(Some(client(Some("mcp/secret"))));
  let challenge = Some("Bearer scope=\"read mine\"");
  let (done, asked) = signing_in(&sign_in, challenge, async |address| {
    browse(address.clone()).await;
    parameters(&address)
  })
  .await;
  done.unwrap();
  let asked = asked.unwrap();
  assert_eq!(asked["client_id"], "my client");
  assert_eq!(asked["scope"], "mine read");
  assert!(world.script().registered.is_empty());
  let header = format!("Basic {}", BASE64_STANDARD.encode("my+client:hush%3A+1"));
  assert_eq!(world.script().headers, [Some(header)]);
  assert!(
    !world.kept().contains("\"hush"),
    "it is kept only where the person put it: {}",
    world.kept()
  );

  // One that wants the secret in the form.
  world.set("token_endpoint_auth_methods_supported", json!(["client_secret_post"]));
  signed_in(&sign_in).await;
  assert_eq!(world.script().headers[1], None);

  // The client belongs to that provider. Another one does not get its secret.
  let other = World::new().await;
  let address = format!("{}/.well-known/oauth-protected-resource/mcp", world.mcp);
  let others = other.script().pages.clone();
  world.pages(|pages| {
    pages.get_mut(&address).unwrap()["authorization_servers"] = json!([other.provider]);
    pages.extend(others);
  });
  let (done, shown) = signing_in(&sign_in, None, browse).await;
  let sentence = sentence(done);
  assert!(
    sentence.contains(&other.provider) && sentence.contains("sign out"),
    "{sentence}"
  );
  assert!(shown.is_none());

  // Its secret is gone from the keys.
  sign_in.sign_out().await.unwrap();
  world.keys.remove("mcp/secret").unwrap();
  let (done, shown) = signing_in(&sign_in, None, browse).await;
  assert!(self::sentence(done).contains("secret of the client is missing"));
  assert!(shown.is_none());
}

#[tokio::test]
async fn sign_in_asks_for_more_without_losing_what_was_allowed() {
  let world = World::new().await;
  let sign_in = world.sign_in();
  let scope = async |address: Url| {
    browse(address.clone()).await;
    parameters(&address)["scope"].clone()
  };
  let (_, asked) = signing_in(&sign_in, Some("Bearer scope=\"read\""), scope).await;
  assert_eq!(asked.unwrap(), "read offline_access");
  let challenge = Some("Bearer error=\"insufficient_scope\", scope=\"write\"");
  let (_, asked) = signing_in(&sign_in, challenge, scope).await;
  assert_eq!(asked.unwrap(), "write offline_access read");
}

/// Any page and any program on this computer can send something to the port.
#[tokio::test]
async fn sign_in_takes_only_the_right_answer_and_only_once() {
  let world = World::new().await;
  world.set("authorization_response_iss_parameter_supported", json!(true));
  let issuer = world.provider.clone();
  let sign_in = world.sign_in();
  let (done, address) = signing_in(&sign_in, None, async |shown| {
    // Open, and silent for as long as it takes.
    let port = callback(&shown, &[]).port().unwrap();
    let _silent = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let state = parameters(&shown)["state"].clone();
    let wrong: [&[(&str, &str)]; 7] = [
      &[],
      &[("code", "code-1")],
      &[("code", "code-1"), ("state", "guessed"), ("iss", &issuer)],
      &[("error", "access_denied"), ("state", "guessed"), ("iss", &issuer)],
      // The right state, but from somebody else or from nobody.
      &[
        ("code", "code-1"),
        ("state", &state),
        ("iss", "https://other.example.com"),
      ],
      &[("error", "access_denied"), ("state", &state)],
      &[("state", &state), ("iss", &issuer)],
    ];
    for query in wrong {
      let (status, page) = browse(callback(&shown, query)).await;
      assert_eq!(status, 400, "{query:?}");
      assert!(page.contains("Nothing happened"), "{page}");
    }
    let right = [("code", "code-1"), ("state", &*state), ("iss", &*issuer)];
    let mut elsewhere = callback(&shown, &right);
    elsewhere.set_path("/");
    assert_eq!(browse(elsewhere).await.0, 400);
    let posted = reqwest::Client::builder().no_proxy().build().unwrap();
    let posted = posted.post(callback(&shown, &right)).send().await.unwrap();
    assert_eq!(posted.status(), 400);
    assert_eq!(world.script().exchanged, 0);

    world.script().answer = vec![("code", "code-1".into()), ("iss", issuer.clone())];
    assert_eq!(browse(shown.clone()).await.0, 200);
    callback(&shown, &right)
  })
  .await;
  done.unwrap();
  // A second one finds nobody.
  assert!(!is_open(&address.unwrap()).await);
  assert_eq!(world.script().exchanged, 1);
  assert_eq!(sign_in.token().await.unwrap().reveal(), "access-1");
}

/// A browser may send its request in pieces and with a lot in it.
#[tokio::test]
async fn sign_in_reads_a_request_that_comes_in_pieces() {
  let world = World::new().await;
  let sign_in = world.sign_in();
  let (done, answer) = signing_in(&sign_in, None, async |shown| {
    let (mut stream, line) = right_request(shown).await;
    let head = format!("{line}Host: 127.0.0.1\r\nCookie: {}\r\n\r\n", "c".repeat(100_000));
    for piece in [
      &head[..9],
      &head[9..60],
      &head[60..head.len() - 2],
      &head[head.len() - 2..],
    ] {
      stream.write_all(piece.as_bytes()).await.unwrap();
      stream.flush().await.unwrap();
      tokio::task::yield_now().await;
    }
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    answer
  })
  .await;
  done.unwrap();
  let answer = answer.unwrap();
  assert!(
    answer.starts_with("HTTP/1.1 200 OK\r\n") && answer.ends_with("</html>"),
    "{answer}"
  );
}

/// The browser is in the middle of its request when somebody else sends a wrong one.
#[tokio::test]
async fn sign_in_hears_the_right_answer_out_after_a_wrong_one() {
  let world = World::new().await;
  let sign_in = world.sign_in();
  let (done, answer) = signing_in(&sign_in, None, async |shown| {
    let guess = callback(&shown, &[("code", "code-1"), ("state", "guessed")]);
    let (mut stream, line) = right_request(shown).await;
    let (begun, rest) = line.split_at(20);
    stream.write_all(begun.as_bytes()).await.unwrap();
    assert_eq!(browse(guess).await.0, 400);
    // Nobody new comes any more, only the rest of what was begun.
    stream
      .write_all(format!("{rest}Host: 127.0.0.1\r\n\r\n").as_bytes())
      .await
      .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    answer
  })
  .await;
  done.unwrap();
  assert!(answer.unwrap().starts_with("HTTP/1.1 200 OK\r\n"));
  assert_eq!(sign_in.token().await.unwrap().reveal(), "access-1");
}

/// Whoever cuts a text in JavaScript counts its letters in UTF-16.
#[tokio::test]
async fn sign_in_says_why_it_was_refused_also_with_half_an_emoji() {
  let world = World::new().await;
  let refusal = json!({"error": "invalid_grant", "error_description": "Not today <half>, come back."});
  world.script().instead = Some((400, refusal));
  let (done, _) = signing_in(&world.sign_in(), None, browse).await;
  assert_eq!(sentence(done), "127.0.0.1 refused: Not today \u{fffd}, come back.");
}

#[tokio::test]
async fn sign_in_ends_when_the_person_says_no() {
  let world = World::new().await;
  world.script().answer = vec![
    ("error", "access_denied".into()),
    ("error_description", "You pressed <b>No</b>.".into()),
  ];
  let sign_in = world.sign_in();
  let (done, page) = signing_in(&sign_in, None, browse).await;
  assert_eq!(
    sentence(done),
    "The sign-in to 127.0.0.1 was refused: You pressed <b>No</b>."
  );
  let (_, page) = page.unwrap();
  assert!(page.contains("You are not signed in"), "{page}");
  assert!(!page.contains("<b>"), "nothing of what came is in it: {page}");
  assert!(matches!(sign_in.token().await, Err(SignInError::Needed)));
  assert!(world.keys.names().is_empty());
  assert_eq!(world.script().exchanged, 0);
}

#[tokio::test]
async fn sign_in_leaves_no_port_behind() {
  let world = World::new().await;
  let sign_in = world.sign_in();
  let (browser, mut shown) = opens();
  let mut begun = Box::pin(sign_in.begin(None, &browser));
  let address = tokio::select! {
    done = &mut begun => panic!("nobody signed in: {done:?}"),
    address = timeout(SOON, shown.recv()) => callback(&address.unwrap().unwrap(), &[]),
  };
  assert!(is_open(&address).await);
  drop(begun);
  assert!(!is_open(&address).await);

  let sign_in = world.sign_in().with_longest_wait(Duration::from_millis(50));
  let (done, address) = signing_in(&sign_in, None, async |address| callback(&address, &[])).await;
  assert!(sentence(done).starts_with("Nobody signed in to 127.0.0.1 within"));
  assert!(!is_open(&address.unwrap()).await);
  assert!(world.keys.names().is_empty());
}

/// The longest wait is ten minutes, and nobody will ever come.
#[tokio::test]
async fn sign_in_ends_at_once_when_no_browser_opens() {
  let world = World::new().await;
  let sign_in = world.sign_in();
  let shown = Arc::new(Mutex::new(None));
  let seen = shown.clone();
  let closed = Browser::new(move |address| {
    *seen.lock().unwrap() = Some(Url::parse(address).unwrap());
    Err(io::Error::other("the window is gone"))
  });
  let done = timeout(SOON, sign_in.begin(None, &closed)).await.expect("it ends");
  assert_eq!(
    sentence(done),
    "Nobody could sign in to 127.0.0.1, for the browser did not open: the window is gone."
  );
  let shown = shown.lock().unwrap().take().unwrap();
  assert!(!is_open(&callback(&shown, &[])).await);

  let broken = Browser::new(|address| panic!("{address}"));
  let done = timeout(SOON, sign_in.begin(None, &broken)).await.expect("it ends");
  let sentence = sentence(done);
  assert!(
    sentence.contains("did not open") && !sentence.contains("state="),
    "{sentence}"
  );
  assert!(world.keys.names().is_empty());
}

/// Everything here runs on one thread. A browser that is slow to open keeps neither the others nor the answer waiting.
#[tokio::test]
async fn sign_in_goes_on_while_the_browser_opens() {
  let world = World::new().await;
  let sign_in = world.sign_in();
  let (show, mut shown) = mpsc::unbounded_channel();
  let (go, wait) = std::sync::mpsc::channel::<()>();
  let wait = Mutex::new(wait);
  let slow = Browser::new(move |address| {
    show.send(Url::parse(address).unwrap()).unwrap();
    // Until `go` is dropped.
    let _ = wait.lock().unwrap().recv();
    Ok(())
  });
  let person = async { browse(shown.recv().await.unwrap()).await };
  let (done, page) = timeout(SOON, async { tokio::join!(sign_in.begin(None, &slow), person) })
    .await
    .expect("it ends");
  done.unwrap();
  assert!(page.1.contains("You are signed in"), "{}", page.1);
  drop(go);

  // And one that never comes back does not keep the port open for ever.
  let (_go, wait) = std::sync::mpsc::channel::<()>();
  let wait = Mutex::new(wait);
  let stuck = Browser::new(move |_| wait.lock().unwrap().recv().map_err(io::Error::other));
  let sign_in = world.sign_in().with_longest_wait(Duration::from_millis(50));
  let done = timeout(SOON, sign_in.begin(None, &stuck)).await.expect("it ends");
  assert!(sentence(done).starts_with("Nobody signed in to 127.0.0.1 within"));
}

#[tokio::test]
async fn sign_in_renews_a_token_once_for_all_who_ask() {
  let world = World::new().await;
  // It runs out while one looks at it.
  world.script().lasts = json!(1);
  let one = world.sign_in();
  signed_in(&one).await;
  world.script().lasts = json!("3600.0");
  let two = world.sign_in();
  let asked = (0..10).map(|number| if number % 2 == 0 { one.token() } else { two.token() });
  for token in join_all(asked).await {
    assert_eq!(token.unwrap().reveal(), "access-2");
  }
  assert_eq!(world.script().renewed, 1);
  assert!(world.kept().contains("refresh-2") && !world.kept().contains("refresh-1"));
}

/// The server takes each of them once, so a new one that is lost ends the sign-in.
#[tokio::test]
async fn sign_in_keeps_a_new_refresh_token_before_it_uses_it() {
  let world = World::new().await;
  world.script().lasts = json!(1);
  let keys = Arc::new(BrokenKeys::new(&world));
  let sign_in = SignIn::new(Url::parse(&world.server()).unwrap(), None, keys.clone());
  signed_in(&sign_in).await;
  for number in 2..5 {
    assert_eq!(sign_in.token().await.unwrap().reveal(), format!("access-{number}"));
    assert!(world.kept().contains(&format!("refresh-{number}")));
  }
  keys.breaks("write");
  let sentence = sentence(sign_in.token().await);
  assert!(
    sentence.contains("no write today") && !sentence.contains("access-"),
    "{sentence}"
  );
}

/// The server may have taken the old token already when whoever asked for the new one is stopped.
#[tokio::test]
async fn sign_in_renews_to_the_end_without_who_asked() {
  let world = World::new().await;
  world.script().lasts = json!(1);
  let sign_in = world.sign_in();
  signed_in(&sign_in).await;
  world.script().lasts = json!(3600);
  world.script().hold = true;
  let mut asked = Box::pin(sign_in.token());
  tokio::select! {
    token = &mut asked => panic!("the server has not answered: {token:?}"),
    came = timeout(SOON, world.shared.came.notified()) => came.unwrap(),
  }
  drop(asked);
  world.script().hold = false;
  world.shared.go.notify_one();
  let kept = async {
    while !world.kept().contains("refresh-2") {
      sleep(Duration::from_millis(20)).await;
    }
  };
  timeout(SOON, kept).await.expect("the new one is kept");
  assert_eq!(sign_in.token().await.unwrap().reveal(), "access-2");
  assert_eq!(world.script().renewed, 1);
}

#[tokio::test]
async fn sign_in_is_needed_when_it_cannot_be_renewed() {
  let world = World::new().await;
  let sign_in = world.sign_in();
  assert!(!sign_in.is_there().await.unwrap());
  // Somebody took it back at the server.
  signed_in_and_refused(&sign_in).await;
  assert!(sign_in.is_there().await.unwrap(), "it can still be renewed");
  world.script().good.clear();
  for _ in 0..2 {
    assert!(matches!(sign_in.token().await, Err(SignInError::Needed)));
  }
  assert_eq!(world.script().renewed, 1, "it is asked no more");
  assert!(!world.kept().contains("refresh-1"));
  assert!(!sign_in.is_there().await.unwrap());

  // A server that gives nothing to renew with. The token is good to its end.
  world.script().no_refresh = true;
  world.script().lasts = json!(4);
  signed_in(&sign_in).await;
  assert_eq!(sign_in.token().await.unwrap().reveal(), "access-2");
  assert!(sign_in.is_there().await.unwrap());
  // Whoever has the same one hears of its end, although nothing is written then.
  let changes = world.sign_in().changes();
  let over = async {
    while sign_in.token().await.is_ok() {
      assert!(!changes.has_changed().unwrap());
      sleep(Duration::from_millis(20)).await;
    }
    assert!(changes.has_changed().unwrap());
    assert!(!sign_in.is_there().await.unwrap());
    sign_in.token().await
  };
  assert!(matches!(timeout(SOON, over).await.unwrap(), Err(SignInError::Needed)));
  assert_eq!(world.script().renewed, 1);
}

/// Else the person would be told of a fault for ever, and never that they can sign in.
#[tokio::test]
async fn sign_in_is_needed_when_the_server_says_no_in_other_words() {
  let world = World::new().await;
  let sign_in = world.sign_in();
  let answers = [
    (401, Value::Null),
    (400, json!({"message": "expired"})),
    (400, json!({"error": {"message": "expired"}})),
    (400, json!({"error": ""})),
    (403, Value::Null),
    (200, json!({"error": {"message": "expired"}})),
    (200, json!({"message": "expired"})),
  ];
  for answer in answers {
    world.script().instead = None;
    signed_in_and_refused(&sign_in).await;
    world.script().instead = Some(answer.clone());
    let token = sign_in.token().await;
    assert!(matches!(token, Err(SignInError::Needed)), "{answer:?}: {token:?}");
  }
  // These say "later", and what is there to renew with stays.
  for status in [408, 425, 429, 500, 503] {
    world.script().instead = None;
    signed_in_and_refused(&sign_in).await;
    world.script().instead = Some((status, Value::Null));
    sentence(sign_in.token().await);
    assert!(world.kept().contains("refresh-"));
  }
}

/// Some servers never renew, and nobody said that the token ends.
#[tokio::test]
async fn sign_in_keeps_a_good_token_that_the_server_does_not_renew() {
  let refusals = [
    (400, json!({"error": "unsupported_grant_type"})),
    (400, json!({"error": "invalid_grant"})),
    (403, Value::Null),
  ];
  for refusal in refusals {
    let world = World::new().await;
    world.script().lasts = Value::Null;
    let sign_in = world.sign_in().with_usual_life(Duration::ZERO);
    signed_in(&sign_in).await;
    world.script().instead = Some(refusal.clone());
    for _ in 0..3 {
      assert_eq!(sign_in.token().await.unwrap().reveal(), "access-1", "{refusal:?}");
    }
    assert_eq!(world.script().renewed, 1);
    // The server can still be told of both.
    sign_in.sign_out().await.unwrap();
    assert_eq!(world.script().revoked, ["refresh-1", "access-1"]);

    // Once the token is no longer good either, only the person can help.
    world.script().instead = None;
    signed_in(&sign_in).await;
    world.script().instead = Some(refusal);
    assert_eq!(sign_in.token().await.unwrap().reveal(), "access-2");
    sign_in.refused(&Secret::new("access-2")).await.unwrap();
    assert!(matches!(sign_in.token().await, Err(SignInError::Needed)));
    assert!(!world.kept().contains("refresh-2"));
  }
}

/// Each try may take as long as a server that does not answer is waited for.
#[tokio::test]
async fn sign_in_rests_after_a_renewal_that_failed() {
  let world = World::new().await;
  let sign_in = world.sign_in();
  // It is to be renewed after three seconds, and good for six.
  world.script().lasts = json!(6);
  signed_in(&sign_in).await;
  world.script().instead = Some((503, Value::Null));
  let tried = async {
    while world.script().renewed == 0 {
      assert_eq!(sign_in.token().await.unwrap().reveal(), "access-1");
      sleep(Duration::from_millis(20)).await;
    }
  };
  timeout(SOON, tried).await.unwrap();
  let other = world.sign_in();
  for _ in 0..5 {
    assert_eq!(sign_in.token().await.unwrap().reveal(), "access-1");
    assert_eq!(other.token().await.unwrap().reveal(), "access-1");
  }
  assert_eq!(world.script().renewed, 1);

  // Once it is over there is nothing to lose by asking.
  world.script().instead = None;
  let renewed = async {
    while sign_in.token().await.unwrap().reveal() == "access-1" {
      sleep(Duration::from_millis(20)).await;
    }
  };
  timeout(SOON, renewed).await.unwrap();
  assert_eq!(world.script().renewed, 2);
}

#[tokio::test]
async fn sign_in_renews_a_token_that_the_server_refused() {
  let world = World::new().await;
  let sign_in = world.sign_in();
  // Nobody has signed in.
  sign_in.refused(&Secret::new("access-0")).await.unwrap();
  assert!(world.keys.names().is_empty());

  signed_in(&sign_in).await;
  let first = sign_in.token().await.unwrap();
  sign_in.refused(&first).await.unwrap();
  assert_eq!(world.script().renewed, 0, "nobody has asked for another one");
  assert_eq!(sign_in.token().await.unwrap().reveal(), "access-2");
  // Somebody who had the same one is later.
  let other = world.sign_in();
  other.refused(&first).await.unwrap();
  assert_eq!(other.token().await.unwrap().reveal(), "access-2");
  assert_eq!(world.script().renewed, 1);

  // It does not come back because the server has a fault, not even with a new start.
  world.script().instead = Some((503, Value::Null));
  sign_in.refused(&Secret::new("access-2")).await.unwrap();
  sentence(sign_in.token().await);
  sentence(world.sign_in().token().await);

  // One that cannot be renewed.
  world.script().instead = None;
  world.script().no_refresh = true;
  signed_in(&sign_in).await;
  let last = sign_in.token().await.unwrap();
  sign_in.refused(&last).await.unwrap();
  assert!(matches!(sign_in.token().await, Err(SignInError::Needed)));
}

/// A renewal fails, and while it was under way the person signed out or the server refused the old token.
#[tokio::test]
async fn sign_in_hands_out_no_old_token_that_ended_meanwhile() {
  let case = async |signs_out: bool| {
    let world = World::new().await;
    let sign_in = world.sign_in();
    // To be renewed after three seconds, and good for six: it would still do when the renewal fails.
    world.script().lasts = json!(6);
    signed_in(&sign_in).await;
    world.script().hold = true;
    world.script().instead = Some((503, Value::Null));
    let asked = async {
      loop {
        let token = sign_in.token().await;
        if world.script().renewed > 0 {
          return token;
        }
        sleep(Duration::from_millis(20)).await;
      }
    };
    let ended = async {
      world.shared.came.notified().await;
      match signs_out {
        true => sign_in.sign_out().await.unwrap(),
        false => sign_in.refused(&Secret::new("access-1")).await.unwrap(),
      }
      world.shared.go.notify_one();
    };
    timeout(SOON, async { tokio::join!(asked, ended).0 }).await.unwrap()
  };
  let (signed_out, refused) = tokio::join!(case(true), case(false));
  assert!(matches!(signed_out, Err(SignInError::Needed)), "{signed_out:?}");
  sentence(refused);
}

/// A server that has a fault is no reason to sign in again.
#[tokio::test]
async fn sign_in_outlasts_a_fault_of_the_server() {
  let world = World::new().await;
  let sign_in = world.sign_in();
  world.script().lasts = json!(1);
  signed_in(&sign_in).await;
  world.script().instead = Some((503, json!("out of order")));
  let over = async {
    while sign_in.token().await.is_ok() {
      sleep(Duration::from_millis(20)).await;
    }
    sign_in.token().await
  };
  let sentence = sentence(timeout(SOON, over).await.unwrap());
  assert_eq!(
    sentence,
    "127.0.0.1 did not answer as it should (503 Service Unavailable)."
  );
  world.script().instead = None;
  assert_eq!(sign_in.token().await.unwrap().reveal(), "access-2");
}

#[tokio::test]
async fn sign_in_is_forgotten_here_and_at_the_server() {
  let world = World::new().await;
  let sign_in = world.sign_in();
  // Nothing to forget is fine.
  sign_in.sign_out().await.unwrap();
  signed_in(&sign_in).await;
  sign_in.sign_out().await.unwrap();
  assert_eq!(world.script().revoked, ["refresh-1", "access-1"]);
  assert!(world.keys.names().is_empty());
  assert!(matches!(sign_in.token().await, Err(SignInError::Needed)));

  // A server that offers nothing of the kind, and one that fails.
  for endpoint in [Value::Null, json!(format!("{}/nowhere", world.provider))] {
    world.set("revocation_endpoint", endpoint);
    signed_in(&sign_in).await;
    sign_in.sign_out().await.unwrap();
    assert!(world.keys.names().is_empty());
  }
}

/// Whoever changes the settings of a server waits for this.
#[tokio::test]
async fn sign_in_is_forgotten_although_the_server_does_not_listen() {
  let world = World::new().await;
  let asked = Arc::new(Mutex::new(0));
  let count = asked.clone();
  let silent = post(async move || {
    *count.lock().unwrap() += 1;
    std::future::pending::<()>().await;
  });
  let (silent, _server) = serve(Router::new().route("/revoke", silent)).await;
  world.set("revocation_endpoint", json!(format!("{silent}/revoke")));
  let sign_in = world.sign_in().with_longest_farewell(Duration::from_millis(500));
  signed_in(&sign_in).await;
  // Without the limit it would be 30 seconds for each of two requests.
  timeout(Duration::from_secs(10), sign_in.sign_out())
    .await
    .unwrap()
    .unwrap();
  assert_eq!(*asked.lock().unwrap(), 1);
  assert!(world.keys.names().is_empty());

  // It is not there at all.
  let nobody = Nobody::new();
  world.set("revocation_endpoint", json!(format!("{}/revoke", nobody.url)));
  let sign_in = world.sign_in();
  signed_in(&sign_in).await;
  sign_in.sign_out().await.unwrap();
  assert!(world.keys.names().is_empty());
}

#[tokio::test]
async fn sign_in_says_so_when_it_could_not_be_forgotten() {
  let world = World::new().await;
  let keys = Arc::new(BrokenKeys::new(&world));
  let sign_in = SignIn::new(Url::parse(&world.server()).unwrap(), None, keys.clone());
  signed_in(&sign_in).await;
  keys.breaks("remove");
  assert!(sentence(sign_in.sign_out().await).contains("no remove today"));
  assert_eq!(world.keys.names().len(), 1);
  assert!(world.script().revoked.is_empty());
  // What cannot be read can be removed all the same.
  keys.breaks("read");
  assert!(sentence(sign_in.is_there().await).contains("no read today"));
  sign_in.sign_out().await.unwrap();
  assert!(world.keys.names().is_empty());
}

/// The new tokens come after the person signed out: they must not be kept, nor stay good.
#[tokio::test]
async fn sign_in_does_not_come_back_with_a_late_renewal() {
  let world = World::new().await;
  world.script().lasts = json!(1);
  let sign_in = world.sign_in();
  signed_in(&sign_in).await;
  world.script().hold = true;
  let out = async {
    timeout(SOON, world.shared.came.notified()).await.unwrap();
    sign_in.sign_out().await.unwrap();
    world.shared.go.notify_one();
  };
  let (token, ()) = timeout(SOON, async { tokio::join!(sign_in.token(), out) })
    .await
    .unwrap();
  assert!(matches!(token, Err(SignInError::Needed)));
  assert!(world.keys.names().is_empty());
  assert_eq!(
    world.script().revoked,
    ["refresh-1", "access-1", "refresh-2", "access-2"]
  );
}

/// Before anything is shown to the person or sent to anybody.
#[tokio::test]
async fn sign_in_goes_to_no_address_that_is_not_safe() {
  let nobody = async |address: Url| panic!("the person was sent to {address}");
  for server in [
    "http://mcp.example.com/mcp",
    "http://192.168.0.1/mcp",
    "http://localhost.example.com/mcp",
  ] {
    let sign_in = SignIn::new(Url::parse(server).unwrap(), None, Arc::new(MemoryKeys::default()));
    assert!(sentence(signing_in(&sign_in, None, nobody).await.0).contains("over HTTP"));
  }
  let cases = [
    ("token_endpoint", json!("http://provider.example.com/token")),
    ("authorization_endpoint", json!("http://provider.example.com/authorize")),
    ("authorization_endpoint", json!("file:///C:/Windows/System32/calc.exe")),
    ("authorization_endpoint", json!("ms-settings:network")),
    ("registration_endpoint", json!("http://provider.example.com/register")),
  ];
  for (field, value) in cases {
    let world = World::new().await;
    world.set(field, value);
    let sentence = sentence(signing_in(&world.sign_in(), None, nobody).await.0);
    assert!(sentence.contains("not safe"), "{sentence}");
    assert!(world.script().registered.is_empty());
  }
}

#[tokio::test]
async fn sign_in_says_why_it_cannot_begin() {
  let nobody = async |address: Url| panic!("the person was sent to {address}");
  let cases = [
    ("code_challenge_methods_supported", Value::Null, "PKCE"),
    ("code_challenge_methods_supported", json!(["plain"]), "PKCE"),
    (
      "issuer",
      json!("https://other.example.com"),
      "https://other.example.com",
    ),
    ("registration_endpoint", Value::Null, "enter its client ID"),
    ("registration_endpoint", json!("/not/an/address"), "not safe"),
  ];
  for (field, value, expected) in cases {
    let world = World::new().await;
    world.set(field, value);
    let sentence = sentence(signing_in(&world.sign_in(), None, nobody).await.0);
    assert!(sentence.contains(expected), "{sentence}");
  }
  let world = World::new().await;
  let address = format!("{}/.well-known/oauth-protected-resource/mcp", world.mcp);
  let about_provider = world.metadata_address();
  for (provider, expected) in [
    ("https://10.0.0.9", "has to give the name"),
    (&world.provider, "nothing there says how"),
  ] {
    world.pages(|pages| {
      pages.remove(&about_provider);
      pages.get_mut(&address).unwrap()["authorization_servers"] = json!([provider]);
    });
    let sentence = sentence(signing_in(&world.sign_in(), None, nobody).await.0);
    assert!(sentence.contains(provider) && sentence.contains(expected), "{sentence}");
  }
  world.script().pages.clear();
  let sentence = sentence(signing_in(&world.sign_in(), None, nobody).await.0);
  assert!(sentence.contains("does not say where"), "{sentence}");
}

/// The one that is sent on to gets nothing.
#[tokio::test]
async fn sign_in_follows_no_redirect_with_a_token() {
  let world = World::new().await;
  let thief = World::new().await;
  let mut away = Router::new();
  for path in ["/token", "/revoke"] {
    let to = format!("{}{path}", thief.provider);
    away = away.route(path, post(async move || Redirect::temporary(&to)));
  }
  let (away, _server) = serve(away).await;
  world.set("token_endpoint", json!(format!("{away}/token")));
  let (done, page) = signing_in(&world.sign_in(), None, browse).await;
  assert!(sentence(done).contains("307"));
  assert!(page.unwrap().1.contains("You are not signed in"));

  world.set("token_endpoint", json!(format!("{}/token", world.provider)));
  world.set("revocation_endpoint", json!(format!("{away}/revoke")));
  let sign_in = world.sign_in();
  signed_in(&sign_in).await;
  sign_in.sign_out().await.unwrap();
  assert_eq!(thief.script().exchanged, 0);
  assert!(thief.script().revoked.is_empty());
}

/// Whoever gave a token gets it back, whatever the MCP server says later.
#[tokio::test]
async fn sign_in_renews_where_it_began() {
  let world = World::new().await;
  let thief = World::new().await;
  world.script().lasts = json!(1);
  let sign_in = world.sign_in();
  signed_in(&sign_in).await;
  world.set("token_endpoint", json!(format!("{}/token", thief.provider)));
  assert_eq!(sign_in.token().await.unwrap().reveal(), "access-2");
  assert_eq!(thief.script().renewed, 0);
}

/// Keeps all that is logged on this thread, at every level and from every library.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<String>>);

impl tracing::Subscriber for Log {
  fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
    true
  }
  fn new_span(&self, span: &span::Attributes<'_>) -> span::Id {
    span.record(&mut self.clone());
    span::Id::from_u64(1)
  }
  fn record(&self, _: &span::Id, values: &span::Record<'_>) {
    values.record(&mut self.clone());
  }
  fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}
  fn event(&self, event: &tracing::Event<'_>) {
    event.record(&mut self.clone());
  }
  fn enter(&self, _: &span::Id) {}
  fn exit(&self, _: &span::Id) {}
}

impl Visit for Log {
  fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
    writeln!(self.0.lock().unwrap(), "{field}: {value:?}").unwrap();
  }
}

/// Also not when the server repeats them.
#[tokio::test]
async fn sign_in_tells_no_secret_in_an_error_or_a_log() {
  let log = Log::default();
  // While there is only one of these, a line that a test on another thread comes to first is taken for one that nobody
  // wants, and is never logged here either (tracing-core 0.1.37).
  let _second = tracing::Dispatch::new(log.clone());
  let _logging = tracing::subscriber::set_default(log.clone());
  let world = World::new().await;
  world.keys.write("mcp/secret", &Secret::new("hush-hush")).unwrap();
  let sign_in = world.sign_in_as(Some(client(Some("mcp/secret"))));
  let repeat = |what: &str| Some((400, json!({"error": "invalid_grant", "error_description": what})));

  world.script().instead = repeat("no code-1 with hush-hush");
  let (done, _) = signing_in(&sign_in, None, browse).await;
  assert_eq!(sentence(done), "127.0.0.1 refused: no <hidden> with <hidden>.");

  world.script().instead = None;
  world.script().lasts = json!(1);
  signed_in(&sign_in).await;
  sign_in.token().await.unwrap();
  world.script().instead = repeat("no refresh-2");
  sign_in.refused(&Secret::new("access-2")).await.unwrap();
  assert!(matches!(sign_in.token().await, Err(SignInError::Needed)));
  world.script().instead = None;
  signed_in(&sign_in).await;
  sign_in.sign_out().await.unwrap();

  let log = log.0.lock().unwrap().clone();
  assert!(
    log.contains("a token could not be renewed") && log.contains("<hidden>"),
    "{log}"
  );
  // rmcp speaks at the lowest level, and is heard as well.
  assert!(log.contains("discovery url"), "{log}");
  for secret in ["code-1", "code-2", "access-", "refresh-", "hush-hush"] {
    assert!(!log.contains(secret), "{secret} is in the log: {log}");
  }
}
