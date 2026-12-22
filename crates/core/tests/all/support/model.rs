//! A model that says what the test wrote down, for the three APIs our agents speak. `prove --fake` uses it too.

use std::collections::VecDeque;
use std::convert::Infallible;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::Response;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

/// What the model answers to one request.
#[derive(Clone, Debug)]
pub enum Say {
  Text(String),
  /// The same, which a chat API sends in three pieces.
  Pieces(String),
  /// Calls a tool, by the name the agent offered it under.
  Call {
    tool: String,
    arguments: Value,
  },
  /// Codex only: JavaScript for its `exec`, to see what can be reached from there.
  Code(String),
  /// Exactly this, for any API. The pieces are written one after the other.
  Raw {
    status: u16,
    headers: Vec<(&'static str, String)>,
    pieces: Vec<Vec<u8>>,
  },
  /// The same, but not before this is cancelled.
  After(CancellationToken, Box<Say>),
}

impl Say {
  pub fn text(text: &str) -> Self {
    Self::Text(text.into())
  }

  pub fn call(tool: &str, arguments: Value) -> Self {
    Self::Call {
      tool: tool.into(),
      arguments,
    }
  }

  pub fn pieces(text: &str) -> Self {
    Self::Pieces(text.into())
  }

  /// Holds it back until `go` is cancelled.
  pub fn after(go: &CancellationToken, say: Self) -> Self {
    Self::After(go.clone(), Box::new(say))
  }
}

/// A request the agent made to the model.
#[derive(Clone, Debug)]
pub struct Asked {
  pub path: String,
  pub headers: HeaderMap,
  pub body: Value,
}

/// A running scripted model. Dropping it closes it.
pub struct Model {
  pub url: String,
  shared: Arc<Mutex<Script>>,
  _server: AbortOnDropHandle<()>,
}

struct Script {
  left: VecDeque<Say>,
  asked: Vec<Asked>,
}

impl Model {
  /// Answers each request with the next line of the script, and with a 400 when there is none left.
  pub async fn start(script: impl IntoIterator<Item = Say>) -> Self {
    let shared = Arc::new(Mutex::new(Script {
      left: script.into_iter().collect(),
      asked: Vec::new(),
    }));
    let (url, server) = serve(Router::new().fallback(answer).with_state(shared.clone())).await;
    Self {
      url,
      shared,
      _server: server,
    }
  }

  pub fn asked(&self) -> Vec<Asked> {
    self
      .shared
      .lock()
      .unwrap_or_else(|broken| broken.into_inner())
      .asked
      .clone()
  }
}

/// Opens a server on a free port of this computer.
pub async fn serve(router: Router) -> (String, AbortOnDropHandle<()>) {
  let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("a free port");
  let url = format!("http://{}", listener.local_addr().expect("it is bound"));
  let router = router.layer(DefaultBodyLimit::disable());
  let server = tokio::spawn(async move { axum::serve(listener, router).await.expect("it runs until dropped") });
  (url, AbortOnDropHandle::new(server))
}

async fn answer(
  State(shared): State<Arc<Mutex<Script>>>,
  method: Method,
  uri: Uri,
  headers: HeaderMap,
  body: Bytes,
) -> Response {
  let path = uri.path().to_owned();
  let Some(api) = Api::of(&path).filter(|_| method == Method::POST) else {
    return reply(
      404,
      &[("content-type", "application/json".into())],
      vec![b"{}".to_vec()],
    );
  };
  let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
  let (number, say) = {
    let mut script = shared.lock().unwrap_or_else(|broken| broken.into_inner());
    script.asked.push(Asked {
      path,
      headers,
      body: body.clone(),
    });
    (script.asked.len(), script.left.pop_front())
  };
  let say = match say {
    Some(Say::After(go, say)) => {
      go.cancelled().await;
      Some(*say)
    }
    say => say,
  };
  let events = match say {
    Some(Say::Raw {
      status,
      headers,
      pieces,
    }) => return reply(status, &headers, pieces),
    Some(say) => api.events(number, &body["model"], say),
    None => {
      let text = json!({"error": {"type": "invalid_request_error", "message": "the script is over"}}).to_string();
      return reply(
        400,
        &[("content-type", "application/json".into())],
        vec![text.into_bytes()],
      );
    }
  };
  let mut text = String::new();
  for event in events {
    if let Some(name) = event["type"].as_str() {
      text += &format!("event: {name}\n");
    }
    text += &format!("data: {event}\n\n");
  }
  if api == Api::Chat {
    text += "data: [DONE]\n\n";
  }
  reply(
    200,
    &[("content-type", "text/event-stream".into())],
    vec![text.into_bytes()],
  )
}

fn reply(status: u16, headers: &[(&'static str, String)], pieces: Vec<Vec<u8>>) -> Response {
  let body = Body::from_stream(futures_util::stream::iter(pieces.into_iter().map(Ok::<_, Infallible>)));
  let mut response = Response::new(body);
  *response.status_mut() = StatusCode::from_u16(status).expect("a status");
  for (name, value) in headers {
    response
      .headers_mut()
      .insert(*name, value.parse().expect("a header's value"));
  }
  response
}

#[derive(Clone, Copy, PartialEq)]
enum Api {
  /// OpenAI's Responses: Codex.
  Responses,
  /// Anthropic's Messages: Claude Code.
  Messages,
  /// Chat completions: our own loop.
  Chat,
}

impl Api {
  fn of(path: &str) -> Option<Self> {
    [
      ("/responses", Self::Responses),
      ("/messages", Self::Messages),
      ("/chat/completions", Self::Chat),
    ]
    .into_iter()
    .find_map(|(end, api)| path.ends_with(end).then_some(api))
  }

  fn events(self, number: usize, model: &Value, say: Say) -> Vec<Value> {
    match self {
      Self::Responses => responses(number, say),
      Self::Messages => messages(number, model, say),
      Self::Chat => chat(number, model, say),
    }
  }
}

fn responses(number: usize, say: Say) -> Vec<Value> {
  let (id, call) = (format!("item_{number}"), format!("call_{number}"));
  let item = match say {
    Say::Text(text) | Say::Pieces(text) => json!({
      "type": "message", "id": id, "role": "assistant", "status": "completed",
      "content": [{"type": "output_text", "text": text, "annotations": []}],
    }),
    Say::Code(code) => json!({
      "type": "custom_tool_call", "id": id, "call_id": call, "namespace": "functions", "name": "exec",
      "input": code, "status": "completed",
    }),
    Say::Call { tool, arguments } => {
      // Codex splits `mcp__harness__read_file`: the server is the namespace. A tool of the person's servers has one more
      // `__` in its name.
      let (namespace, name) = match tool.match_indices("__").nth(1) {
        Some((end, _)) => (&tool[..end], &tool[end + 2..]),
        None => ("functions", &*tool),
      };
      json!({
        "type": "function_call", "id": id, "call_id": call, "namespace": namespace, "name": name,
        "arguments": arguments.to_string(), "status": "completed",
      })
    }
    Say::Raw { .. } | Say::After(..) => unreachable!("sent as it is"),
  };
  let response = format!("response_{number}");
  let usage = json!({"input_tokens": 10, "output_tokens": 5, "total_tokens": 15});
  vec![
    json!({"type": "response.created", "response": {"id": response}}),
    json!({"type": "response.output_item.done", "output_index": 0, "item": item}),
    json!({"type": "response.completed", "response": {"id": response, "usage": usage}}),
  ]
}

fn messages(number: usize, model: &Value, say: Say) -> Vec<Value> {
  let (block, delta, reason) = match say {
    Say::Text(text) | Say::Pieces(text) => (
      json!({"type": "text", "text": ""}),
      json!({"type": "text_delta", "text": text}),
      "end_turn",
    ),
    Say::Call { tool, arguments } => (
      json!({"type": "tool_use", "id": format!("toolu_{number}"), "name": tool, "input": {}}),
      json!({"type": "input_json_delta", "partial_json": arguments.to_string()}),
      "tool_use",
    ),
    Say::Code(_) => panic!("only Codex runs code"),
    Say::Raw { .. } | Say::After(..) => unreachable!("sent as it is"),
  };
  let message = json!({
    "id": format!("msg_{number}"), "type": "message", "role": "assistant", "model": model, "content": [],
    "stop_reason": null, "stop_sequence": null, "usage": {"input_tokens": 10, "output_tokens": 1},
  });
  let stop = json!({"stop_reason": reason, "stop_sequence": null});
  vec![
    json!({"type": "message_start", "message": message}),
    json!({"type": "content_block_start", "index": 0, "content_block": block}),
    json!({"type": "content_block_delta", "index": 0, "delta": delta}),
    json!({"type": "content_block_stop", "index": 0}),
    json!({"type": "message_delta", "delta": stop, "usage": {"output_tokens": 5}}),
    json!({"type": "message_stop"}),
  ]
}

fn chat(number: usize, model: &Value, say: Say) -> Vec<Value> {
  let said = |text: &str| json!({"role": "assistant", "content": text});
  let (deltas, reason) = match say {
    Say::Text(text) => (vec![said(&text)], "stop"),
    Say::Pieces(text) => (in_pieces(&text).map(said).to_vec(), "stop"),
    Say::Call { tool, arguments } => {
      let function = json!({"name": tool, "arguments": arguments.to_string()});
      let call = json!({"index": 0, "id": format!("call_{number}"), "type": "function", "function": function});
      (
        vec![json!({"role": "assistant", "content": null, "tool_calls": [call]})],
        "tool_calls",
      )
    }
    Say::Code(_) => panic!("only Codex runs code"),
    Say::Raw { .. } | Say::After(..) => unreachable!("sent as it is"),
  };
  let chunk = |delta: Value, reason: Value, usage: Value| {
    json!({
      "id": format!("chat_{number}"), "object": "chat.completion.chunk", "model": model,
      "choices": [{"index": 0, "delta": delta, "finish_reason": reason}], "usage": usage,
    })
  };
  let usage = json!({"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15});
  let deltas = deltas.into_iter().map(|delta| chunk(delta, Value::Null, Value::Null));
  deltas
    .chain([chunk(json!({"content": ""}), json!(reason), usage)])
    .collect()
}

/// About as long each. Those of a very short text can be empty.
fn in_pieces(text: &str) -> [&str; 3] {
  let (first, rest) = text.split_at(text.floor_char_boundary(text.len() / 3));
  let (second, third) = rest.split_at(rest.floor_char_boundary(rest.len() / 2));
  [first, second, third]
}
