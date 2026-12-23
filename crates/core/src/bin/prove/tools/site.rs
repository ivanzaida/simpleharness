//! What the agent finds at 127.0.0.1: a page, a search engine that takes the place of Google, and an MCP server.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use serde_json::{Value, json};
use simpleharness_link::server::{Server, ServerPlace};
use simpleharness_link::settings::ServerForm;
use tokio_util::task::AbortOnDropHandle;
use url::{Url, form_urlencoded};

use super::super::model::serve;
use super::super::window::Trouble;
use super::task::{COUNT, SEARCH, SERVER, SHELF, Words};

/// Dropping it closes it.
pub struct Site {
  address: Url,
  _served: AbortOnDropHandle<()>,
}

impl Site {
  pub async fn open(words: &Words) -> Result<Self, Trouble> {
    let router = Router::new()
      .route("/notice", get(notice))
      .route("/search", get(search))
      .route("/mcp", any(mcp))
      .with_state(Arc::new(words.clone()));
    let (address, served) = serve(router).await;
    Ok(Self {
      address: Url::parse(&address)?,
      _served: served,
    })
  }

  fn at(&self, path: &str) -> Url {
    let mut address = self.address.clone();
    address.set_path(path);
    address
  }

  pub fn notice(&self) -> Url {
    self.at("notice")
  }

  pub fn engine(&self) -> Url {
    self.at("search")
  }

  /// The MCP server, as a person would add it.
  pub fn server(&self) -> ServerForm {
    ServerForm {
      server: Server {
        name: SERVER.into(),
        on: true,
        place: ServerPlace::Web {
          url: self.at("mcp"),
          headers: Vec::new(),
          client: None,
        },
        timeout: Duration::from_secs(60),
      },
      typed: BTreeMap::new(),
    }
  }
}

fn page(title: &str, body: &str) -> Response {
  let html = format!("<!doctype html><meta charset=utf-8><title>{title}</title><main>{body}</main>");
  ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], html).into_response()
}

async fn notice(State(words): State<Arc<Words>>) -> Response {
  let body = format!(
    "<h1>Notice of the week</h1><p>The new prices count from Monday.</p><p>The word of the week is {}.</p>",
    words.week
  );
  page("Notice of the week", &body)
}

/// Nobody is at that address, and nothing asks for it.
async fn search(uri: Uri) -> Response {
  let query = uri.query().unwrap_or_default();
  let is_known = form_urlencoded::parse(query.as_bytes()).any(|(name, value)| name == "q" && value == SEARCH);
  page(
    "Search",
    match is_known {
      true => {
        "<div><a href='https://formats.example/csv'><h3>Comma separated values</h3></a><p>One line for each record.</p></div>"
      }
      false => "<p>Nothing was found</p>",
    },
  )
}

async fn mcp(State(words): State<Arc<Words>>, method: Method, body: Bytes) -> Response {
  if method != Method::POST {
    return StatusCode::METHOD_NOT_ALLOWED.into_response();
  }
  let message: Value = serde_json::from_slice(&body).unwrap_or_default();
  if message["id"].is_null() {
    return StatusCode::ACCEPTED.into_response();
  }
  let (part, answer) = match result(&words, &message) {
    Ok(result) => ("result", result),
    Err(why) => ("error", json!({"code": -32601, "message": why})),
  };
  let answer = json!({"jsonrpc": "2.0", "id": message["id"], part: answer});
  ([(header::CONTENT_TYPE, "application/json")], answer.to_string()).into_response()
}

fn result(words: &Words, message: &Value) -> Result<Value, &'static str> {
  let params = &message["params"];
  let arguments = &params["arguments"];
  let said = |text: String, failed: bool| json!({"content": [{"type": "text", "text": text}], "isError": failed});
  Ok(match message["method"].as_str().unwrap_or_default() {
    "initialize" => json!({
      "protocolVersion": "2025-11-25",
      "capabilities": {"tools": {}, "resources": {}},
      "serverInfo": {"name": SERVER, "version": "1"},
    }),
    "tools/list" => json!({"tools": tools(words)}),
    "tools/call" => match params["name"].as_str() {
      Some(COUNT) => said(format!("There are 37. Signed: {}", words.signed), false),
      Some(SHELF) if arguments["$season"] == words.season.as_str() => {
        said(format!("It is on the shelf {}.", words.shelf), false)
      }
      Some(SHELF) => said(
        "That is not the season. The description of this tool has the word for `$season`.".into(),
        true,
      ),
      _ => return Err("There is no such tool"),
    },
    "resources/list" => json!({"resources": [
      {"uri": words.document(), "name": "The next delivery", "mimeType": "text/plain"},
    ]}),
    "resources/read" if params["uri"] == words.document() => json!({"contents": [{
      "uri": params["uri"], "mimeType": "text/plain",
      "text": format!("The next delivery comes on Monday. Its driver asks for {}.", words.driver),
    }]}),
    "resources/read" => return Err("There is no such document"),
    _ => return Err("Method not found"),
  })
}

/// Not every model API takes an argument with a `$` in its name. So the second tool is in no request and has to be found.
fn tools(words: &Words) -> Value {
  let text = |about: &str| json!({"type": "string", "description": about});
  let found = format!(
    "Says on which shelf something is, in one season of the year. The word of this season is {}.",
    words.season
  );
  json!([
    {
      "name": COUNT,
      "description": "Counts how many of something the shop has.",
      "inputSchema": {"type": "object", "properties": {"item": text("What to count, such as `apple`.")}, "required": ["item"]},
    },
    {
      "name": SHELF,
      "description": found,
      "inputSchema": {
        "type": "object",
        "properties": {"$season": text("The word of the season."), "item": text("What to look for, such as `apple`.")},
        "required": ["$season", "item"],
      },
    },
  ])
}
