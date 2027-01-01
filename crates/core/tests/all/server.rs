use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::support::meeting::Meeting;
use futures_util::future::BoxFuture;
use reqwest::{Method, Response};
use serde_json::{Value, json};
use simpleharness_core::agent::ToolAccess;
use simpleharness_core::server::ToolServer;
use simpleharness_core::tools::{Image, ToolAnswer, ToolCall, ToolDefinition, Toolbox};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::timeout;

const SOON: Duration = Duration::from_secs(60);
/// Shorter than the 15 seconds between two signs of life of the server, or one of those could let a test pass.
const BEFORE_A_SIGN_OF_LIFE: Duration = Duration::from_secs(10);

struct Tools {
  calls: Mutex<Vec<(String, ToolCall)>>,
  news: UnboundedSender<&'static str>,
}

struct TellsWhenDropped(UnboundedSender<&'static str>);

impl Drop for TellsWhenDropped {
  fn drop(&mut self) {
    let _ = self.0.send("dropped");
  }
}

impl Toolbox for Tools {
  fn definitions(&self) -> Vec<ToolDefinition> {
    vec![ToolDefinition {
      name: "echo".into(),
      description: "Says it again.".into(),
      parameters: json!({"type": "object", "properties": {"word": {"type": "string"}}, "required": ["word"]}),
    }]
  }

  fn call<'a>(&'a self, agent: &'a str, call: ToolCall) -> BoxFuture<'a, ToolAnswer> {
    self.calls.lock().unwrap().push((agent.into(), call.clone()));
    Box::pin(async move {
      match call.tool.as_str() {
        "echo" => ToolAnswer::ok(call.arguments["word"].as_str().unwrap_or_default()),
        "wait" => {
          let _tells = TellsWhenDropped(self.news.clone());
          let _ = self.news.send("started");
          std::future::pending().await
        }
        "ten minutes" => {
          tokio::time::sleep(Duration::from_secs(601)).await;
          ToolAnswer::ok("still here")
        }
        "panic" => panic!("on purpose"),
        "picture" => ToolAnswer {
          images: vec![Image {
            media_type: "image/png".into(),
            bytes: Arc::from(*b"seen"),
          }],
          ..ToolAnswer::failed("It failed after this.")
        },
        other => ToolAnswer::failed(format!("There is no `{other}`; take `echo`.")),
      }
    })
  }
}

async fn start() -> (ToolServer, Arc<Tools>, UnboundedReceiver<&'static str>) {
  let (news, heard) = unbounded_channel();
  let tools = Arc::new(Tools {
    calls: Mutex::default(),
    news,
  });
  (
    ToolServer::start(tools.clone(), "the agent").await.unwrap(),
    tools,
    heard,
  )
}

async fn next(news: &mut UnboundedReceiver<&'static str>) -> &'static str {
  timeout(SOON, news.recv()).await.expect("news in time").unwrap()
}

/// Written out by hand, so that a fault of rmcp's cannot hide itself.
pub struct Client {
  http: reqwest::Client,
  access: ToolAccess,
  version: &'static str,
  session: Option<String>,
}

impl Client {
  pub async fn connect(access: &ToolAccess, version: &'static str) -> Self {
    let client = Self::greet(access, version).await;
    client.notify("notifications/initialized", json!({})).await;
    client
  }

  async fn greet(access: &ToolAccess, version: &'static str) -> Self {
    let mut client = Self {
      http: reqwest::Client::new(),
      access: access.clone(),
      version,
      session: None,
    };
    let params = json!({
      "protocolVersion": version, "capabilities": {}, "clientInfo": {"name": "test", "version": "1"},
    });
    let reply = client.post(1, "initialize", params).await;
    client.session = reply
      .headers()
      .get("mcp-session-id")
      .map(|id| id.to_str().unwrap().to_owned());
    let answer = read(reply).await;
    assert_eq!(answer["result"]["protocolVersion"], version, "{answer}");
    assert_eq!(answer["result"]["serverInfo"]["name"], "harness");
    client
  }

  fn request(&self, method: Method) -> reqwest::RequestBuilder {
    let mut request = self
      .http
      .request(method, &self.access.url)
      .bearer_auth(self.access.token.reveal())
      .header("Accept", "application/json, text/event-stream")
      .header("Content-Type", "application/json")
      .header("MCP-Protocol-Version", self.version);
    if let Some(session) = &self.session {
      request = request.header("Mcp-Session-Id", session);
    }
    request
  }

  pub async fn post(&self, id: u64, method: &str, params: Value) -> Response {
    let message = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
    self.send(message.to_string()).await
  }

  async fn send(&self, message: String) -> Response {
    let reply = self.request(Method::POST).body(message).send();
    timeout(SOON, reply).await.expect("an answer in time").unwrap()
  }

  pub async fn notify(&self, method: &str, params: Value) {
    let message = json!({"jsonrpc": "2.0", "method": method, "params": params});
    let reply = self.request(Method::POST).body(message.to_string()).send();
    assert_eq!(timeout(SOON, reply).await.unwrap().unwrap().status(), 202);
  }

  pub async fn begin(&self, id: u64, tool: &str, arguments: Value) -> Response {
    self
      .post(id, "tools/call", json!({"name": tool, "arguments": arguments}))
      .await
  }

  pub async fn call(&self, id: u64, tool: &str, arguments: Value) -> Value {
    let answer = read(self.begin(id, tool, arguments).await).await;
    assert_eq!(answer["id"], id);
    answer
  }
}

pub async fn read(reply: Response) -> Value {
  let text = timeout(SOON, reply.text())
    .await
    .expect("the reply ends in time")
    .unwrap();
  let event = text.lines().filter_map(|line| line.strip_prefix("data: ")).next_back();
  serde_json::from_str(event.unwrap_or(&text)).unwrap_or_else(|error| panic!("{error} in {text:?}"))
}

#[tokio::test]
async fn server_takes_the_id_that_a_call_has_in_the_turn() {
  let (server, tools, _news) = start().await;
  let client = Client::connect(server.access(), "2025-11-25").await;
  let long = "x".repeat(201);
  let cases = [
    (json!({"claudecode/toolUseId": "toolu_1"}), "toolu_1"),
    (json!({}), "11"),
    (json!({"claudecode/toolUseId": 7}), "12"),
    (json!({"claudecode/toolUseId": " "}), "13"),
    (json!({"claudecode/toolUseId": long}), "14"),
    // Codex sends these, and its steps have neither.
    (json!({"itemId": "item_1", "callId": "call_1"}), "15"),
    (Value::Null, "16"),
  ];
  for (at, (meta, expected)) in cases.into_iter().enumerate() {
    let mut params = json!({"name": "echo", "arguments": {"word": "hello"}, "_meta": meta});
    if meta.is_null() {
      params.as_object_mut().unwrap().remove("_meta");
    }
    let answer = read(client.post(10 + at as u64, "tools/call", params).await).await;
    assert_eq!(answer["result"]["content"][0]["text"], "hello", "{answer}");
    let (_, call) = tools.calls.lock().unwrap().pop().unwrap();
    assert_eq!(call.id, expected, "{meta}");
    assert_eq!(call.arguments, json!({"word": "hello"}));
  }
}

/// Claude Code passes on half an emoji that its model wrote, and serde cannot read one.
#[tokio::test]
async fn server_takes_half_an_emoji_for_a_letter_that_is_missing() {
  let (server, tools, _news) = start().await;
  let client = Client::connect(server.access(), "2025-11-25").await;
  let call = |id: u64, word: &str| {
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {
      "name": "echo", "arguments": {"word": "<>"}, "_meta": {"claudecode/toolUseId": "toolu_<>"},
    }})
    .to_string()
    .replace("<>", word)
  };
  for (id, word, expected) in [
    (2, r"ab \ud83d cd", "ab \u{fffd} cd"),
    (3, r"\ud83d\udea2 \\ud83d \udea2", "\u{1f6a2} \\ud83d \u{fffd}"),
  ] {
    let answer = read(client.send(call(id, word)).await).await;
    assert_eq!(answer["id"], id, "{answer}");
    assert_eq!(answer["result"]["content"][0]["text"], expected, "{answer}");
    let (_, call) = tools.calls.lock().unwrap().pop().unwrap();
    assert_eq!(call.arguments, json!({"word": expected}));
    assert_eq!(call.id, format!("toolu_{expected}"));
  }

  let cut = call(4, r"\ud83d").replace("}}", "}");
  let long = |id: u64, length: usize| {
    let call = call(id, "long");
    let room = " ".repeat(length - call.len());
    call + &room
  };
  for (wrong, status) in [(cut, 400), (long(5, (4 << 20) + 1), 413)] {
    let reply = client.send(wrong).await;
    assert_eq!(reply.status(), status);
    assert_ne!(reply.text().await.unwrap(), "");
  }
  assert!(tools.calls.lock().unwrap().is_empty());
  let answer = read(client.send(long(6, 4 << 20)).await).await;
  assert_eq!(answer["result"]["content"][0]["text"], "long", "{answer}");
}

#[tokio::test]
async fn server_tells_nothing_to_those_without_the_token() {
  let (server, tools, _) = start().await;
  let access = server.access();
  let token = access.token.reveal();
  assert_eq!(token.len(), 64);
  assert!(!format!("{access:?}").contains(token));
  let (another, ..) = start().await;
  assert_ne!(token, another.access().token.reveal());

  let list = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}).to_string();
  let almost = format!(
    "Bearer {}{}",
    &token[..63],
    if token.ends_with('0') { "1" } else { "0" }
  );
  let http = reqwest::Client::new();
  let base = access.url.strip_suffix("/mcp").unwrap();
  for authorization in [
    None,
    Some("Bearer ".to_owned()),
    Some(token.to_owned()),
    Some(almost),
    Some(format!("Bearer {token}0")),
    Some(format!("Bearer {}", another.access().token.reveal())),
  ] {
    for method in [Method::GET, Method::POST, Method::DELETE, Method::OPTIONS] {
      for path in ["/mcp", "/", "/.well-known/oauth-protected-resource"] {
        let mut request = http
          .request(method.clone(), format!("{base}{path}"))
          .header("Accept", "application/json, text/event-stream")
          .header("Content-Type", "application/json")
          .body(list.clone());
        if let Some(value) = &authorization {
          request = request.header("Authorization", value);
        }
        let reply = request.send().await.unwrap();
        assert_eq!(reply.status(), 401, "{method} {path} {authorization:?}");
        assert_eq!(reply.text().await.unwrap(), "");
      }
    }
  }
  assert!(tools.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn server_refuses_web_pages_and_other_host_names() {
  let (server, tools, _) = start().await;
  let client = Client::connect(server.access(), "2025-11-25").await;
  let call = json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "echo", "arguments": {}}});
  for (header, value) in [
    ("Host", "example.com"),
    ("Host", "127.0.0.1:1"),
    ("Host", "localhost"),
    ("Origin", "https://example.com"),
    ("Origin", "null"),
    ("Origin", "http://127.0.0.1"),
  ] {
    for request in [client.request(Method::POST), client.request(Method::GET)] {
      let reply = request
        .header(header, value)
        .body(call.to_string())
        .send()
        .await
        .unwrap();
      assert_eq!(reply.status(), 403, "{header}: {value}");
    }
  }
  assert!(tools.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn server_lists_and_calls_tools_in_both_protocols() {
  for version in ["2025-06-18", "2025-11-25"] {
    let (server, tools, _) = start().await;
    let client = Client::connect(server.access(), version).await;

    let listed = read(client.post(2, "tools/list", json!({})).await).await;
    let listed = listed["result"]["tools"].as_array().unwrap().clone();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["name"], "echo");
    assert_eq!(listed[0]["description"], "Says it again.");
    assert_eq!(listed[0]["inputSchema"], tools.definitions()[0].parameters);
    // Without it Claude Code keeps a long answer from its model.
    assert_eq!(listed[0]["_meta"]["anthropic/maxResultSizeChars"], 500_000);

    let said = client.call(3, "echo", json!({"word": "\u{fc}ber\ncr\u{e8}me"})).await;
    let expected = json!([{"type": "text", "text": "\u{fc}ber\ncr\u{e8}me"}]);
    assert_eq!(said["result"]["content"], expected, "{said}");
    assert_ne!(said["result"]["isError"], true);

    let refused = client.call(4, "rm", json!({"path": "."})).await;
    assert_eq!(refused["result"]["isError"], true, "{refused}");
    assert_eq!(
      refused["result"]["content"][0]["text"],
      "There is no `rm`; take `echo`."
    );

    let calls = tools.calls.lock().unwrap().clone();
    let seen: Vec<_> = calls
      .iter()
      .map(|(agent, call)| (agent.as_str(), call.tool.as_str(), &call.arguments))
      .collect();
    assert_eq!(
      seen[0],
      ("the agent", "echo", &json!({"word": "\u{fc}ber\ncr\u{e8}me"}))
    );
    assert_eq!(seen[1], ("the agent", "rm", &json!({"path": "."})));
    assert_ne!(calls[0].1.id, calls[1].1.id);
  }
}

#[tokio::test]
async fn server_sends_a_client_of_the_newest_protocol_to_one_it_speaks() {
  let (server, ..) = start().await;
  let newest = "2026-07-28";
  let message = json!({"jsonrpc": "2.0", "id": "discover", "method": "server/discover", "params": {"_meta": {
    "io.modelcontextprotocol/protocolVersion": newest,
    "io.modelcontextprotocol/clientInfo": {"name": "claude-code", "version": "2.1.312"},
    "io.modelcontextprotocol/clientCapabilities": {},
  }}});
  let reply = reqwest::Client::new()
    .post(&server.access().url)
    .bearer_auth(server.access().token.reveal())
    .header("Accept", "application/json, text/event-stream")
    .header("Content-Type", "application/json")
    .header("MCP-Protocol-Version", newest)
    .header("Mcp-Method", "server/discover")
    .body(message.to_string())
    .send()
    .await
    .unwrap();
  let answer = read(reply).await;
  assert_eq!(answer["error"]["code"], -32022, "{answer}");
  let supported = answer["error"]["data"]["supported"].as_array().unwrap();
  assert!(supported.contains(&json!("2025-11-25")) && !supported.contains(&json!(newest)));
}

#[tokio::test]
async fn server_drops_a_call_when_the_client_goes_away() {
  let (server, _, mut news) = start().await;
  let client = Client::connect(server.access(), "2025-06-18").await;
  let reply = client.begin(7, "wait", json!({})).await;
  assert_eq!(next(&mut news).await, "started");
  drop(reply);
  assert_eq!(
    timeout(BEFORE_A_SIGN_OF_LIFE, news.recv()).await,
    Ok(Some("dropped"))
  );
  assert_eq!(
    client.call(8, "echo", json!({"word": "on"})).await["result"]["content"][0]["text"],
    "on"
  );
}

#[tokio::test]
async fn server_drops_a_call_the_client_cancels_and_no_other() {
  let (server, _, mut news) = start().await;
  let client = Client::connect(server.access(), "2025-11-25").await;
  let other = Client::connect(server.access(), "2025-11-25").await;
  let _kept = client.begin(7, "wait", json!({})).await;
  assert_eq!(next(&mut news).await, "started");
  let _untouched = other.begin(7, "wait", json!({})).await;
  assert_eq!(next(&mut news).await, "started");

  client
    .notify(
      "notifications/cancelled",
      json!({"requestId": 7, "reason": "took too long"}),
    )
    .await;
  assert_eq!(next(&mut news).await, "dropped");
  assert_eq!(
    client.call(8, "echo", json!({"word": "on"})).await["result"]["content"][0]["text"],
    "on"
  );
  assert!(news.try_recv().is_err(), "the other client's call is gone too");
}

#[tokio::test]
async fn server_drops_a_call_when_the_session_ends() {
  let (server, _, mut news) = start().await;
  let client = Client::connect(server.access(), "2025-06-18").await;
  let _reply = client.begin(7, "wait", json!({})).await;
  assert_eq!(next(&mut news).await, "started");
  assert!(
    client
      .request(Method::DELETE)
      .send()
      .await
      .unwrap()
      .status()
      .is_success()
  );
  assert_eq!(next(&mut news).await, "dropped");
}

#[tokio::test]
async fn server_is_closed_when_dropped() {
  let (server, tools, mut news) = start().await;
  let access = server.access().clone();
  let client = Client::connect(&access, "2025-11-25").await;
  let _reply = client.begin(7, "wait", json!({})).await;
  let listening = client.request(Method::GET).send().await.unwrap();
  assert_eq!(listening.status(), 200);
  assert_eq!(next(&mut news).await, "started");
  drop(server);
  assert_eq!(next(&mut news).await, "dropped");
  timeout(SOON, listening.text()).await.expect("the stream ends").unwrap();

  // The port may be that of another test by now, and there our token is not known.
  let answers = async || {
    let reply = client.request(Method::GET).send().await;
    reply.is_ok_and(|reply| reply.status().is_success())
  };
  let refused = async { while answers().await {} };
  timeout(SOON, refused).await.expect("nobody listens any more");
  assert_eq!(tools.calls.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn server_lets_go_of_the_tools_when_dropped() {
  let (server, tools, mut news) = start().await;
  let access = server.access().clone();
  let _greeting = Client::greet(&access, "2025-11-25").await;
  let idle = Client::connect(&access, "2025-11-25").await;
  drop(Client::connect(&access, "2025-06-18").await);
  let _listening = idle.request(Method::GET).send().await.unwrap();
  let waiting = Client::connect(&access, "2025-06-18").await;
  let _reply = waiting.begin(7, "wait", json!({})).await;
  assert_eq!(next(&mut news).await, "started");

  let held = Arc::downgrade(&tools);
  drop(tools);
  assert!(held.upgrade().is_some());
  drop(server);
  let gone = async {
    while held.upgrade().is_some() {
      tokio::task::yield_now().await;
    }
  };
  timeout(SOON, gone).await.expect("nobody holds the tools any more");
}

#[tokio::test]
async fn server_answers_other_calls_while_one_waits_and_after_a_panic() {
  let (server, _, mut news) = start().await;
  let client = Client::connect(server.access(), "2025-11-25").await;
  let _reply = client.begin(7, "wait", json!({})).await;
  assert_eq!(next(&mut news).await, "started");
  let failed = client.call(8, "panic", json!({})).await;
  assert_eq!(failed["result"]["isError"], true, "{failed}");
  assert_eq!(
    client.call(9, "echo", json!({"word": "on"})).await["result"]["content"][0]["text"],
    "on"
  );
  assert!(news.try_recv().is_err());
}

#[tokio::test]
async fn server_does_not_lose_the_pictures_of_what_failed() {
  let (server, ..) = start().await;
  let client = Client::connect(server.access(), "2025-11-25").await;
  let failed = client.call(7, "picture", json!({})).await;
  let expected = json!([
    {"type": "text", "text": "It failed after this."},
    {"type": "image", "data": "c2Vlbg==", "mimeType": "image/png"},
  ]);
  assert_eq!(failed["result"]["content"], expected, "{failed}");
  assert_eq!(failed["result"]["isError"], true, "{failed}");
}

#[tokio::test]
#[ignore = "takes ten minutes"]
async fn server_waits_ten_minutes_for_a_call() {
  let (server, ..) = start().await;
  let client = Client::connect(server.access(), "2025-06-18").await;
  let reply = client.begin(7, "ten minutes", json!({})).await;
  let text = timeout(Duration::from_secs(660), reply.text()).await.unwrap().unwrap();
  assert!(text.contains("still here"), "{text}");
  assert_eq!(
    client.call(8, "echo", json!({"word": "on"})).await["result"]["content"][0]["text"],
    "on"
  );
}

#[tokio::test]
async fn server_says_which_tools_run_beside_each_other() {
  let server = ToolServer::start(Arc::new(Meeting::new()), "the agent").await.unwrap();
  let client = Client::connect(server.access(), "2025-11-25").await;
  let listed = read(client.post(2, "tools/list", json!({})).await).await;
  let [delegate, edit] = &listed["result"]["tools"].as_array().unwrap()[..] else {
    panic!("{listed}")
  };
  assert_eq!(delegate["annotations"], json!({"readOnlyHint": true}));
  assert_eq!(edit.get("annotations"), None);
}
