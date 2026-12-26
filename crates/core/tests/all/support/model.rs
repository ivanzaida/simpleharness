use std::collections::VecDeque;
use std::convert::Infallible;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::Response;
use futures_util::stream::{self, Stream, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

#[derive(Clone, Debug)]
pub enum Say {
  Text(String),
  Pieces(String),
  /// Not for Codex.
  Half {
    beginning: String,
    breaks_off: CancellationToken,
  },
  Call {
    tool: String,
    arguments: Value,
  },
  /// Codex only: JavaScript for its `exec`.
  Code(String),
  /// Only calls, but for Codex.
  AtOnce(Vec<Say>),
  Raw {
    status: u16,
    headers: Vec<(&'static str, String)>,
    pieces: Vec<Vec<u8>>,
  },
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

  pub fn half(beginning: &str, breaks_off: &CancellationToken) -> Self {
    Self::Half {
      beginning: beginning.into(),
      breaks_off: breaks_off.clone(),
    }
  }

  pub fn json(status: u16, answer: Value) -> Self {
    Self::Raw {
      status,
      headers: vec![("content-type", "application/json".into())],
      pieces: vec![answer.to_string().into_bytes()],
    }
  }

  pub fn after(go: &CancellationToken, say: Self) -> Self {
    Self::After(go.clone(), Box::new(say))
  }
}

#[derive(Clone, Debug)]
pub struct Asked {
  pub path: String,
  pub headers: HeaderMap,
  pub body: Value,
}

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
  let mut held = None;
  let events = match say {
    Some(Say::Half { beginning, breaks_off }) => {
      held = Some(breaks_off);
      let ends =
        |event: &Value| event["type"] == "content_block_stop" || !event["choices"][0]["finish_reason"].is_null();
      let events = api.events(number, &body["model"], Say::Pieces(beginning)).into_iter();
      events.take_while(|event| !ends(event)).collect()
    }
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
  if api == Api::Chat && held.is_none() {
    text += "data: [DONE]\n\n";
  }
  let rest = stream::once(async move {
    if let Some(held) = held {
      held.cancelled().await;
    }
    Vec::new()
  });
  respond(
    200,
    &[("content-type", "text/event-stream".into())],
    stream::iter([text.into_bytes()]).chain(rest),
  )
}

fn reply(status: u16, headers: &[(&'static str, String)], pieces: Vec<Vec<u8>>) -> Response {
  respond(status, headers, stream::iter(pieces))
}

fn respond(
  status: u16,
  headers: &[(&'static str, String)],
  pieces: impl Stream<Item = Vec<u8>> + Send + 'static,
) -> Response {
  let mut response = Response::new(Body::from_stream(pieces.map(Ok::<_, Infallible>)));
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
  Responses,
  Messages,
  Chat,
  /// It takes only [`Say::json`].
  Search,
}

impl Api {
  fn of(path: &str) -> Option<Self> {
    [
      ("/responses", Self::Responses),
      ("/messages", Self::Messages),
      ("/chat/completions", Self::Chat),
      ("/alpha/search", Self::Search),
    ]
    .into_iter()
    .find_map(|(end, api)| path.ends_with(end).then_some(api))
  }

  fn events(self, number: usize, model: &Value, say: Say) -> Vec<Value> {
    match self {
      Self::Responses => responses(number, say),
      Self::Messages => messages(number, model, say),
      Self::Chat => chat(number, model, say),
      Self::Search => panic!("a search has no {say:?}"),
    }
  }
}

fn responses(number: usize, say: Say) -> Vec<Value> {
  let items = match say {
    Say::AtOnce(all) => {
      let all = all.into_iter().enumerate();
      all
        .map(|(place, say)| response_item(&format!("{number}_{place}"), say))
        .collect()
    }
    say => vec![response_item(&number.to_string(), say)],
  };
  let response = format!("response_{number}");
  let usage = json!({"input_tokens": 10, "output_tokens": 5, "total_tokens": 15});
  let items = items.into_iter().enumerate();
  let items =
    items.map(|(place, item)| json!({"type": "response.output_item.done", "output_index": place, "item": item}));
  let begins = json!({"type": "response.created", "response": {"id": response}});
  let ends = json!({"type": "response.completed", "response": {"id": response, "usage": usage}});
  [begins].into_iter().chain(items).chain([ends]).collect()
}

fn response_item(name: &str, say: Say) -> Value {
  let (id, call) = (format!("item_{name}"), format!("call_{name}"));
  match say {
    Say::Text(text) | Say::Pieces(text) => json!({
      "type": "message", "id": id, "role": "assistant", "status": "completed",
      "content": [{"type": "output_text", "text": text, "annotations": []}],
    }),
    Say::Code(code) => json!({
      "type": "custom_tool_call", "id": id, "call_id": call, "namespace": "functions", "name": "exec",
      "input": code, "status": "completed",
    }),
    Say::Call { tool, arguments } => {
      // Codex splits `mcp__harness__read_file`: the server is the namespace. A tool of the person's servers has one
      // more `__` in its name.
      let own = tool.split_once('.');
      let (namespace, name) = own.unwrap_or_else(|| match tool.match_indices("__").nth(1) {
        Some((end, _)) => (&tool[..end], &tool[end + 2..]),
        None => ("functions", &*tool),
      });
      json!({
        "type": "function_call", "id": id, "call_id": call, "namespace": namespace, "name": name,
        "arguments": arguments.to_string(), "status": "completed",
      })
    }
    Say::AtOnce(_) => panic!("one inside another"),
    Say::Half { .. } | Say::Raw { .. } | Say::After(..) => unreachable!("sent as it is"),
  }
}

fn messages(number: usize, model: &Value, say: Say) -> Vec<Value> {
  let said = |text: &str| json!({"type": "text_delta", "text": text});
  let text = json!({"type": "text", "text": ""});
  let called = |id: String, say: Say| {
    let Say::Call { tool, arguments } = say else {
      panic!("only calls come at once")
    };
    let block = json!({"type": "tool_use", "id": id, "name": tool, "input": {}});
    (
      block,
      vec![json!({"type": "input_json_delta", "partial_json": arguments.to_string()})],
    )
  };
  let (blocks, reason) = match say {
    Say::Text(whole) => (vec![(text, vec![said(&whole)])], "end_turn"),
    Say::Pieces(whole) => (vec![(text, in_pieces(&whole).map(said).to_vec())], "end_turn"),
    call @ Say::Call { .. } => (vec![called(format!("toolu_{number}"), call)], "tool_use"),
    Say::AtOnce(all) => {
      let all = all.into_iter().zip(1..);
      let all = all.map(|(call, place): (Say, u32)| called(format!("toolu_{number}_{place}"), call));
      (all.collect(), "tool_use")
    }
    Say::Code(_) => panic!("only for Codex"),
    Say::Half { .. } | Say::Raw { .. } | Say::After(..) => unreachable!("sent as it is"),
  };
  let message = json!({
    "id": format!("msg_{number}"), "type": "message", "role": "assistant", "model": model, "content": [],
    "stop_reason": null, "stop_sequence": null, "usage": {"input_tokens": 10, "output_tokens": 1},
  });
  let stop = json!({"stop_reason": reason, "stop_sequence": null});
  let mut events = vec![json!({"type": "message_start", "message": message})];
  for (index, (block, deltas)) in blocks.into_iter().enumerate() {
    events.push(json!({"type": "content_block_start", "index": index, "content_block": block}));
    let deltas = deltas.into_iter();
    events.extend(deltas.map(|delta| json!({"type": "content_block_delta", "index": index, "delta": delta})));
    events.push(json!({"type": "content_block_stop", "index": index}));
  }
  events.push(json!({"type": "message_delta", "delta": stop, "usage": {"output_tokens": 5}}));
  events.push(json!({"type": "message_stop"}));
  events
}

fn chat(number: usize, model: &Value, say: Say) -> Vec<Value> {
  let said = |text: &str| json!({"role": "assistant", "content": text});
  let call = |index: usize, id: String, say: Say| {
    let Say::Call { tool, arguments } = say else {
      panic!("only calls come at once")
    };
    let function = json!({"name": tool, "arguments": arguments.to_string()});
    json!({"index": index, "id": id, "type": "function", "function": function})
  };
  let calls = |calls: Vec<Value>| vec![json!({"role": "assistant", "content": null, "tool_calls": calls})];
  let (deltas, reason) = match say {
    Say::Text(text) => (vec![said(&text)], "stop"),
    Say::Pieces(text) => (in_pieces(&text).map(said).to_vec(), "stop"),
    one @ Say::Call { .. } => (calls(vec![call(0, format!("call_{number}"), one)]), "tool_calls"),
    Say::AtOnce(all) => {
      let all = all.into_iter().enumerate();
      let all = all.map(|(index, one)| call(index, format!("call_{number}_{}", index + 1), one));
      (calls(all.collect()), "tool_calls")
    }
    Say::Code(_) => panic!("only for Codex"),
    Say::Half { .. } | Say::Raw { .. } | Say::After(..) => unreachable!("sent as it is"),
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

fn in_pieces(text: &str) -> [&str; 3] {
  let (first, rest) = text.split_at(text.floor_char_boundary(text.len() / 3));
  let (second, third) = rest.split_at(rest.floor_char_boundary(rest.len() / 2));
  [first, second, third]
}
