//! Stands in for our tool server where an agent is tested alone.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use simpleharness_core::agent::ToolAccess;
use simpleharness_core::secret::Secret;
use simpleharness_core::tools::ToolAnswer;
use tokio_util::task::AbortOnDropHandle;

use super::model::serve;

const TOKEN: &str = "token-of-the-stand-in";

/// Offers `read_file` and `edit_file`, runs neither, and keeps what it was called with. Dropping it closes it.
pub struct StandIn {
  pub access: ToolAccess,
  shared: Arc<Mutex<Shared>>,
  _server: AbortOnDropHandle<()>,
}

struct Shared {
  answers: VecDeque<ToolAnswer>,
  calls: Vec<(String, Value)>,
}

impl StandIn {
  /// Answers each call with the next of these, and with "ok" when there is none left.
  pub async fn start(answers: impl IntoIterator<Item = ToolAnswer>) -> Self {
    let shared = Arc::new(Mutex::new(Shared {
      answers: answers.into_iter().collect(),
      calls: Vec::new(),
    }));
    let (url, server) = serve(
      Router::new()
        .route("/mcp", axum::routing::any(answer))
        .with_state(shared.clone()),
    )
    .await;
    let access = ToolAccess {
      url: format!("{url}/mcp"),
      token: Secret::new(TOKEN),
    };
    Self {
      access,
      shared,
      _server: server,
    }
  }

  /// The tools called, with their arguments.
  pub fn calls(&self) -> Vec<(String, Value)> {
    self.shared.lock().unwrap().calls.clone()
  }
}

async fn answer(State(shared): State<Arc<Mutex<Shared>>>, method: Method, headers: HeaderMap, body: Bytes) -> Response {
  if headers
    .get(header::AUTHORIZATION)
    .is_none_or(|value| value != &format!("Bearer {TOKEN}"))
  {
    return StatusCode::UNAUTHORIZED.into_response();
  }
  if method == Method::DELETE {
    return StatusCode::OK.into_response();
  }
  if method != Method::POST {
    return StatusCode::METHOD_NOT_ALLOWED.into_response();
  }
  let message: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
  let Some(id) = message.get("id") else {
    return StatusCode::ACCEPTED.into_response();
  };
  let params = &message["params"];
  let result = match message["method"].as_str() {
    Some("initialize") => json!({
      "protocolVersion": params["protocolVersion"],
      "capabilities": {"tools": {}},
      "serverInfo": {"name": ToolAccess::SERVER, "version": "0"},
    }),
    Some("tools/list") => json!({"tools": [
      tool("read_file", "Reads a text file.", &["path"], json!({
        "path": {"type": "string"}, "offset": {"type": "integer"}, "limit": {"type": "integer"},
      })),
      tool("edit_file", "Replaces text in a file.", &["path", "old_string", "new_string"], json!({
        "path": {"type": "string"}, "old_string": {"type": "string"}, "new_string": {"type": "string"},
        "replace_all": {"type": "boolean"},
      })),
    ]}),
    Some("tools/call") => {
      let mut shared = shared.lock().unwrap();
      let name = params["name"].as_str().unwrap_or_default().to_owned();
      shared.calls.push((name, params["arguments"].clone()));
      let answer = shared.answers.pop_front().unwrap_or(ToolAnswer::ok("ok"));
      json!({"content": [{"type": "text", "text": answer.text}], "isError": answer.failed})
    }
    _ => {
      let error = json!({"code": -32601, "message": "no such method"});
      return json(&json!({"jsonrpc": "2.0", "id": id, "error": error}));
    }
  };
  json(&json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

fn tool(name: &str, description: &str, required: &[&str], properties: Value) -> Value {
  let schema = json!({"type": "object", "properties": properties, "required": required});
  json!({"name": name, "description": description, "inputSchema": schema})
}

fn json(value: &Value) -> Response {
  ([(header::CONTENT_TYPE, "application/json")], value.to_string()).into_response()
}
