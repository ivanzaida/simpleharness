//! Stands in for somebody's MCP server, on the web or as a program. It speaks the protocol by hand, so that the tests do
//! not only show that rmcp understands itself.

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::Response;
use futures_util::StreamExt;
use futures_util::stream::{once, unfold};
use serde_json::{Value, json};
use simpleharness_core::mcp::{Field, Server, ServerPlace};
use tokio::net::{TcpListener, TcpSocket};
use tokio::sync::{Notify, broadcast};
use tokio::time::timeout;
use tokio_util::task::AbortOnDropHandle;

pub const SOON: Duration = Duration::from_secs(20);
/// Is sent as the first half of an emoji, which no text of Rust can have.
const HALF: &str = "<half>";
/// The kind of a program that writes one byte for each letter, as Python does it on Windows if nobody tells it otherwise.
pub const OLD_LETTERS: &str = "old letters";

/// A server on the web. Dropping it takes it off the net.
pub struct Web {
  pub port: u16,
  shared: Arc<Shared>,
  _served: AbortOnDropHandle<()>,
}

struct Shared {
  script: Mutex<Script>,
  heard: Mutex<Vec<Heard>>,
  hears: Notify,
  news: broadcast::Sender<Value>,
  let_go: Notify,
}

/// What it says. The tool `wait` answers when it is let go, at `vanish` the connection breaks, and others that are not in
/// `answers` say their name. It allows its lists and documents to be kept for an hour, as servers do since 2026-07-28.
#[derive(Default)]
pub struct Script {
  pub tools: Vec<Value>,
  /// The results of tools, or of other methods, or an `error`.
  pub answers: HashMap<String, Value>,
  /// Its lists of documents, by their cursor; the first has the empty one.
  pub documents: HashMap<String, Value>,
  pub templates: Vec<Value>,
  /// What reading a document gives.
  pub contents: HashMap<String, Value>,
  /// Refuses everything with this status, this `WWW-Authenticate` and this body, which may be JSON.
  pub refuses: Option<(u16, Option<String>, String)>,
  /// Refuses only this method.
  pub refuses_only: Option<&'static str>,
  /// Takes nobody without one of these tokens.
  pub takes: Option<Vec<String>>,
  /// What is at its other addresses, by their path.
  pub pages: HashMap<String, Value>,
  /// Answers everything but the greeting in a stream.
  pub streams: bool,
  /// Says that its tools are others whenever it is asked for them.
  pub restless: bool,
  /// It forgets those who came before when this changes.
  pub session: usize,
}

/// A message that arrived; of a request without one, only the headers and its method: `GET`, `DELETE`.
#[derive(Clone, Debug)]
pub struct Heard {
  pub method: String,
  pub message: Value,
  pub headers: HeaderMap,
}

pub fn tool(name: &str) -> Value {
  json!({
    "name": name,
    "description": format!("Does {name}."),
    "inputSchema": {"type": "object", "properties": {"word": {"type": "string"}}}
  })
}

/// A tool `cut` and its answer, of a server that cuts what it says anywhere. It gives what it has found in both forms, and
/// `JSON.stringify` writes the half out.
pub fn cuts() -> (Value, Value) {
  let mut cut = tool("cut");
  cut["description"] = format!("Cuts {HALF}").into();
  let texts = [&format!("a {HALF}"), r#"{"found":"\ud83d"}"#];
  let content = texts.map(|text| json!({"type": "text", "text": text}));
  (cut, json!({"content": content, "structuredContent": {"found": HALF}}))
}

/// A port at which one server comes after another. It is taken all the time, also while nobody listens there: a port that
/// was only given back could be that of another test in the next moment.
pub struct Port(TcpSocket);

impl Port {
  pub fn new() -> Self {
    Self(Self::socket(0))
  }

  pub fn listen(&self) -> TcpListener {
    let port = self.0.local_addr().unwrap().port();
    Self::socket(port).listen(1024).unwrap()
  }

  /// Two can have the same port if both say that they share it.
  fn socket(port: u16) -> TcpSocket {
    let socket = TcpSocket::new_v4().unwrap();
    socket.set_reuseaddr(true).unwrap();
    socket.bind(([127, 0, 0, 1], port).into()).unwrap();
    socket
  }
}

impl Web {
  pub async fn start(tools: &[&str]) -> Self {
    let tools = tools.iter().map(|name| tool(name)).collect();
    Self::with(Script {
      tools,
      ..Script::default()
    })
    .await
  }

  pub async fn with(script: Script) -> Self {
    Self::on(TcpListener::bind("127.0.0.1:0").await.unwrap(), script)
  }

  pub fn on(listener: TcpListener, script: Script) -> Self {
    let port = listener.local_addr().unwrap().port();
    let shared = Arc::new(Shared {
      script: Mutex::new(script),
      heard: Mutex::default(),
      hears: Notify::new(),
      news: broadcast::Sender::new(16),
      let_go: Notify::new(),
    });
    let router = Router::new()
      .route("/mcp", axum::routing::any(answer))
      .fallback(page)
      .with_state(shared.clone());
    let served = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    Self {
      port,
      shared,
      _served: AbortOnDropHandle::new(served),
    }
  }

  pub fn server(&self, name: &str) -> Server {
    self.with_headers(name, Vec::new())
  }

  pub fn with_headers(&self, name: &str, headers: Vec<Field>) -> Server {
    Server {
      name: name.into(),
      on: true,
      place: ServerPlace::Web {
        url: format!("http://127.0.0.1:{}/mcp", self.port).parse().unwrap(),
        headers,
        client: None,
      },
      timeout: SOON,
    }
  }

  pub fn script(&self) -> MutexGuard<'_, Script> {
    self.shared.script.lock().unwrap()
  }

  /// Tells it to all who listen.
  pub fn tell(&self, method: &str) {
    let _ = self.shared.news.send(json!({"jsonrpc": "2.0", "method": method}));
  }

  /// Has one call of `wait` answer.
  pub fn let_go(&self) {
    self.shared.let_go.notify_one();
  }

  pub fn heard(&self, method: &str) -> Vec<Heard> {
    let heard = self.shared.heard.lock().unwrap();
    heard.iter().filter(|heard| heard.method == method).cloned().collect()
  }

  /// Waits until it has heard this so many times, and gives the last.
  pub async fn hears(&self, method: &str, times: usize) -> Heard {
    let hears = async {
      loop {
        let next = self.shared.hears.notified();
        tokio::pin!(next);
        next.as_mut().enable();
        if let Some(heard) = self.heard(method).get(times - 1) {
          return heard.clone();
        }
        next.await;
      }
    };
    timeout(SOON, hears)
      .await
      .unwrap_or_else(|_| panic!("it never heard `{method}`"))
  }
}

async fn page(State(shared): State<Arc<Shared>>, uri: Uri) -> Response {
  let page = shared.script.lock().unwrap().pages.get(uri.path()).cloned();
  let Some(page) = page else {
    return empty(StatusCode::NOT_FOUND);
  };
  let response = Response::builder().header("Content-Type", "application/json");
  response.body(page.to_string().into()).unwrap()
}

async fn answer(State(shared): State<Arc<Shared>>, method: Method, headers: HeaderMap, body: Bytes) -> Response {
  let message: Value = serde_json::from_slice(&body).unwrap_or_default();
  let asks = message["method"].as_str().unwrap_or(method.as_str()).to_owned();
  shared.heard.lock().unwrap().push(Heard {
    method: asks.clone(),
    message: message.clone(),
    headers: headers.clone(),
  });
  shared.hears.notify_waiters();

  let script = shared.script.lock().unwrap();
  let refuses = script.refuses_only.is_none_or(|only| only == asks);
  if let Some((status, challenge, body)) = script.refuses.as_ref().filter(|_| refuses) {
    let mut response = Response::builder().status(*status);
    if body.starts_with('{') {
      response = response.header("Content-Type", "application/json");
    }
    if let Some(challenge) = challenge {
      response = response.header("WWW-Authenticate", challenge);
    }
    return response.body(body.clone().into()).unwrap();
  }
  let bearer = headers.get("authorization").map(|given| given.to_str().unwrap());
  let is_good = |token: &String| bearer == Some(&format!("Bearer {token}"));
  if script.takes.as_ref().is_some_and(|takes| !takes.iter().any(is_good)) {
    return empty(StatusCode::UNAUTHORIZED);
  }
  let session = format!("session-{}", script.session);
  let known = headers
    .get("mcp-session-id")
    .is_some_and(|given| given == session.as_str());
  if asks != "initialize" && !known {
    return empty(StatusCode::NOT_FOUND);
  }
  if method == Method::GET {
    let news = unfold(shared.news.subscribe(), |mut news| async {
      Some((event(&news.recv().await.ok()?), news))
    });
    return stream(Body::from_stream(news));
  }
  let id = &message["id"];
  if method == Method::DELETE || id.is_null() {
    return empty(StatusCode::ACCEPTED);
  }
  let arguments = &message["params"];
  let mut result = match asks.as_str() {
    asks if script.answers.contains_key(asks) => script.answers[asks].clone(),
    "initialize" => greeting(),
    "tools/list" => {
      if script.restless {
        let _ = shared
          .news
          .send(json!({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"}));
      }
      json!({"tools": script.tools})
    }
    "tools/call" if arguments["name"] == "wait" => {
      let progress =
        json!({"jsonrpc": "2.0", "method": "notifications/message", "params": {"level": "info", "data": 1}});
      let (answer, shared) = (reply(id, said("waited")), shared.clone());
      let answers = async move {
        shared.let_go.notified().await;
        event(&answer)
      };
      return stream(Body::from_stream(
        once(async move { event(&progress) }).chain(once(answers)),
      ));
    }
    "tools/call" if arguments["name"] == "vanish" => {
      drop(script);
      // It ends the task of this connection, and writes nothing about it.
      std::panic::resume_unwind(Box::new("vanished"));
    }
    "tools/call" => {
      let name = arguments["name"].as_str().unwrap();
      let result = script.answers.get(name).cloned();
      let answer = reply(id, result.unwrap_or_else(|| said(name)));
      // One of the two ways in which a server may answer. The others here come in the other one.
      return stream(Body::from_stream(once(async move { event(&answer) })));
    }
    "resources/list" => {
      let cursor = arguments["cursor"].as_str().unwrap_or_default();
      script
        .documents
        .get(cursor)
        .cloned()
        .unwrap_or(json!({"resources": []}))
    }
    "resources/templates/list" if !script.templates.is_empty() => json!({"resourceTemplates": script.templates}),
    "resources/read" => match script.contents.get(arguments["uri"].as_str().unwrap()) {
      Some(contents) => json!({"contents": contents}),
      None => json!({"error": {"code": -32002, "message": "Resource not found", "data": {"uri": arguments["uri"]}}}),
    },
    _ => json!({"error": {"code": -32601, "message": "Method not found"}}),
  };
  if result.get("error").is_none() && asks != "initialize" {
    result["ttlMs"] = 3_600_000.into();
  }
  let answer = reply(id, result);
  if script.streams && asks != "initialize" {
    return stream(Body::from_stream(once(async move { event(&answer) })));
  }
  let response = Response::builder()
    .header("Content-Type", "application/json")
    .header("Mcp-Session-Id", session);
  response.body(sent(&answer).into()).unwrap()
}

fn event(message: &Value) -> Result<String, std::convert::Infallible> {
  Ok(format!("data: {}\n\n", sent(message)))
}

fn sent(message: &Value) -> String {
  message.to_string().replace(HALF, "\\ud83d")
}

fn stream(body: Body) -> Response {
  let response = Response::builder().header("Content-Type", "text/event-stream");
  response.body(body).unwrap()
}

fn empty(status: StatusCode) -> Response {
  Response::builder().status(status).body(Body::empty()).unwrap()
}

fn greeting() -> Value {
  json!({
    "protocolVersion": "2025-11-25",
    "capabilities": {"tools": {"listChanged": true}, "resources": {}},
    "serverInfo": {"name": "stand-in", "version": "1"}
  })
}

fn reply(id: &Value, result: Value) -> Value {
  let field = if result.get("error").is_some() {
    "error"
  } else {
    "result"
  };
  let result = result.get("error").cloned().unwrap_or(result);
  json!({"jsonrpc": "2.0", "id": id, field: result})
}

pub fn said(text: &str) -> Value {
  json!({"content": [{"type": "text", "text": text}]})
}

/// This test program, started once more as a server on this computer. `kind` says how it behaves.
pub fn program(name: &str, kind: &str, environment: Vec<Field>) -> Server {
  let mut environment = environment;
  environment.push(super::open("STAND_IN", kind));
  let arguments = [
    "--exact",
    "servers::stand_in::servers_program_that_stands_in",
    "--ignored",
    "--nocapture",
  ];
  Server {
    name: name.into(),
    on: true,
    place: ServerPlace::Program {
      command: std::env::current_exe().unwrap().to_str().unwrap().into(),
      arguments: arguments.map(str::to_owned).into(),
      folder: None,
      environment,
    },
    timeout: SOON,
  }
}

/// `SECRET` in its environment is repeated wherever it can be.
#[test]
#[ignore = "started by the tests of this file"]
fn servers_program_that_stands_in() {
  let Ok(kind) = std::env::var("STAND_IN") else {
    return;
  };
  let secret = std::env::var("SECRET").unwrap_or_default();
  match kind.as_str() {
    "sleeps" => {
      if let Ok(file) = std::env::var("PID_FILE") {
        std::fs::write(file, std::process::id().to_string()).unwrap();
      }
      loop {
        std::thread::sleep(SOON);
      }
    }
    "dies at once" => {
      eprintln!("cannot start: the key {secret} is wrong");
      std::process::exit(3);
    }
    _ => {}
  }
  // The test harness has greeted already, and this is one more line that is no message.
  println!("Ready! My key is {secret}");
  let mut asked: Option<Value> = None;
  let mut answers = Vec::new();
  let mut tools = vec![
    tool("facts"),
    tool("die"),
    tool("last"),
    tool("child"),
    tool("grow"),
    tool("asks"),
  ];
  if kind == "cuts" {
    tools = vec![cuts().0];
  }
  if kind == OLD_LETTERS {
    tools = vec![tool("size")];
    tools[0]["description"] = "Größe".into();
  }
  for line in std::io::stdin().lock().lines() {
    let message: Value = serde_json::from_str(&line.unwrap()).unwrap();
    let id = &message["id"];
    if message["method"].is_null() {
      // An answer to one of our own questions.
      answers.push(message["error"]["code"].clone());
      answers.push(message["result"]["action"].clone());
      if let Some(asked) = asked.take_if(|_| answers.len() == 4) {
        say(&reply(&asked, said(&Value::from(answers.clone()).to_string())));
      }
      continue;
    }
    if id.is_null() {
      continue;
    }
    let arguments = &message["params"];
    let result = match (message["method"].as_str().unwrap(), arguments["name"].as_str()) {
      ("initialize", _) => greeting(),
      ("tools/list", _) => json!({"tools": tools}),
      (_, Some("facts")) => said(
        &json!({
          "pid": std::process::id(),
          "folder": std::env::current_dir().unwrap(),
          "variable": std::env::var("VARIABLE").ok(),
          "secret": secret.len(),
        })
        .to_string(),
      ),
      (_, Some("die")) => {
        eprintln!("out of order, {secret}");
        std::process::exit(7);
      }
      (_, Some("last")) => {
        // An end without the end of a line.
        print!("{}", reply(id, said("last words")));
        std::io::stdout().flush().unwrap();
        std::process::exit(0);
      }
      (_, Some("cut")) => cuts().1,
      (_, Some("size")) => said("Größe: 12 cm"),
      (_, Some("child")) => {
        let arguments: Vec<_> = std::env::args().skip(1).collect();
        // It holds our stdout and stderr, as a program that a server starts often does.
        let child = Command::new(std::env::current_exe().unwrap())
          .args(arguments)
          .env("STAND_IN", "sleeps")
          .stdin(Stdio::null())
          .spawn();
        said(&child.unwrap().id().to_string())
      }
      (_, Some("grow")) => {
        tools.push(tool("new"));
        say(&json!({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"}));
        said("grown")
      }
      (_, Some("asks")) => {
        asked = Some(id.clone());
        let messages = json!([{"role": "user", "content": {"type": "text", "text": "Think for me."}}]);
        let sampling = json!({"messages": messages, "maxTokens": 9});
        say(&json!({"jsonrpc": "2.0", "id": "s", "method": "sampling/createMessage", "params": sampling}));
        let form = json!({"message": "Your name?", "requestedSchema": {"type": "object", "properties": {}}});
        say(&json!({"jsonrpc": "2.0", "id": "e", "method": "elicitation/create", "params": form}));
        continue;
      }
      _ => json!({"error": {"code": -32601, "message": "Method not found"}}),
    };
    say(&reply(id, result));
  }
  // Its stdin is closed. A good server ends now.
  if kind == "stays" {
    std::thread::sleep(SOON * 10);
  }
}

fn say(message: &Value) {
  let mut line = format!("{}\n", sent(message)).into_bytes();
  if std::env::var("STAND_IN").is_ok_and(|kind| kind == OLD_LETTERS) {
    let letters = String::from_utf8(line).unwrap();
    line = letters.chars().map(|letter| u8::try_from(letter).unwrap()).collect();
  }
  let mut stdout = std::io::stdout().lock();
  stdout.write_all(&line).unwrap();
  stdout.flush().unwrap();
}
