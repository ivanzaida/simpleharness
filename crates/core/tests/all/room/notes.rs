//! A small MCP server of the person's, on this computer. The tests of `servers` have one that can do much more.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt;
use futures_util::stream::pending;
use serde_json::{Value, json};
use simpleharness_core::mcp::{Server, ServerPlace};
use tokio::sync::mpsc;
use tokio_util::task::AbortOnDropHandle;

use crate::support::model::serve;

/// So many tools that none of them is told to the model with every request.
const TOOLS: usize = 41;

/// Has `note_1` and more, which say their name, a document `notes://a`, and `wait`, which never answers.
pub struct Notes {
  url: String,
  /// `waits` when somebody waits for that answer, and `left` when they no longer do.
  pub news: mpsc::UnboundedReceiver<&'static str>,
  _server: AbortOnDropHandle<()>,
}

impl Notes {
  pub async fn start() -> Self {
    let (tell, news) = mpsc::unbounded_channel();
    let router = Router::new()
      .route("/mcp", axum::routing::any(answer))
      .with_state(Arc::new(tell));
    let (url, server) = serve(router).await;
    Self {
      url,
      news,
      _server: server,
    }
  }

  pub fn server(&self) -> Server {
    Server {
      name: "notes".into(),
      on: true,
      place: ServerPlace::Web {
        url: format!("{}/mcp", self.url).parse().unwrap(),
        headers: Vec::new(),
        client: None,
      },
      timeout: Duration::from_secs(600),
    }
  }
}

type Tell = Arc<mpsc::UnboundedSender<&'static str>>;

struct Leaves(Tell);

impl Drop for Leaves {
  fn drop(&mut self) {
    let _ = self.0.send("left");
  }
}

async fn answer(State(tell): State<Tell>, method: Method, body: Bytes) -> Response {
  if method != Method::POST {
    return StatusCode::METHOD_NOT_ALLOWED.into_response();
  }
  let message: Value = serde_json::from_slice(&body).unwrap();
  if message["id"].is_null() {
    return StatusCode::ACCEPTED.into_response();
  }
  let name = message["params"]["name"].as_str();
  let result = match message["method"].as_str().unwrap() {
    "initialize" => json!({
      "protocolVersion": "2025-11-25",
      "capabilities": {"tools": {}, "resources": {}},
      "serverInfo": {"name": "notes", "version": "1"},
    }),
    "tools/list" => {
      let names = (1..TOOLS).map(|number| format!("note_{number}")).chain(["wait".into()]);
      let tools = names
        .map(|name| json!({"name": name, "description": format!("Does {name}."), "inputSchema": {"type": "object"}}));
      json!({"tools": tools.collect::<Vec<_>>()})
    }
    "tools/call" if name == Some("wait") => {
      let leaves = Leaves(tell.clone());
      let _ = tell.send("waits");
      let never = pending::<Result<Bytes, std::io::Error>>().inspect(move |_| {
        let _ = &leaves;
      });
      return ([(header::CONTENT_TYPE, "text/event-stream")], Body::from_stream(never)).into_response();
    }
    "tools/call" => json!({"content": [{"type": "text", "text": name}]}),
    "resources/list" => json!({"resources": [{"uri": "notes://a", "name": "A note"}]}),
    "resources/read" => json!({"contents": [{"uri": "notes://a", "text": "Buy milk."}]}),
    _ => {
      let error = json!({"code": -32601, "message": "Method not found"});
      return json_text(&json!({"jsonrpc": "2.0", "id": message["id"], "error": error}));
    }
  };
  json_text(&json!({"jsonrpc": "2.0", "id": message["id"], "result": result}))
}

fn json_text(value: &Value) -> Response {
  ([(header::CONTENT_TYPE, "application/json")], value.to_string()).into_response()
}
