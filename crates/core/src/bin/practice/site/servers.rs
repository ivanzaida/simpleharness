//! The MCP servers of the site, one that works at once and one that wants a sign-in. Their names and tools are those of
//! the drawings; what they answer is always the same.

use axum::body::Bytes;
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

use super::json as answered;

pub const GITHUB: &str = "GitHub";
pub const FIGMA: &str = "Figma";

/// A tool with the texts that it takes, those that it needs first.
struct Offer {
  name: &'static str,
  does: &'static str,
  needs: &'static [&'static str],
  may_have: &'static [&'static str],
}

const fn offer(
  name: &'static str,
  does: &'static str,
  needs: &'static [&'static str],
  may_have: &'static [&'static str],
) -> Offer {
  Offer {
    name,
    does,
    needs,
    may_have,
  }
}

const REPO: &[&str] = &["repo"];
const OF_GITHUB: [Offer; 18] = [
  offer(
    "create_issue",
    "Opens an issue.",
    &["repo", "title"],
    &["body", "labels"],
  ),
  offer("list_issues", "Lists the issues of a repository.", REPO, &["state"]),
  offer(
    "get_issue",
    "Shows one issue with its comments.",
    &["repo", "number"],
    &[],
  ),
  offer(
    "update_issue",
    "Changes an issue.",
    &["repo", "number"],
    &["title", "body", "state"],
  ),
  offer(
    "add_issue_comment",
    "Writes a comment.",
    &["repo", "number", "body"],
    &[],
  ),
  offer("search_issues", "Finds issues in all repositories.", &["query"], &[]),
  offer(
    "create_pull_request",
    "Opens a pull request.",
    &["repo", "title", "head"],
    &["base", "body"],
  ),
  offer(
    "list_pull_requests",
    "Lists the pull requests of a repository.",
    REPO,
    &["state"],
  ),
  offer("get_pull_request", "Shows one pull request.", &["repo", "number"], &[]),
  offer(
    "merge_pull_request",
    "Merges a pull request.",
    &["repo", "number"],
    &["method"],
  ),
  offer(
    "get_pull_request_diff",
    "Shows what a pull request changes.",
    &["repo", "number"],
    &[],
  ),
  offer("search_code", "Finds code in all repositories.", &["query"], &[]),
  offer(
    "get_file_contents",
    "Shows a file of a repository.",
    &["repo", "path"],
    &["ref"],
  ),
  offer("list_commits", "Lists the commits of a branch.", REPO, &["branch"]),
  offer("create_branch", "Makes a branch.", &["repo", "branch"], &["from"]),
  offer("list_branches", "Lists the branches of a repository.", REPO, &[]),
  offer("list_releases", "Lists the releases of a repository.", REPO, &[]),
  offer("get_me", "Says who is signed in.", &[], &[]),
];
const OF_FIGMA: [Offer; 3] = [
  offer("get_design_context", "Describes a frame in words.", &["frame"], &[]),
  offer("get_metadata", "Lists the frames of a file.", &["file"], &[]),
  offer(
    "get_variables",
    "Lists the colours and sizes of a file.",
    &["file"],
    &[],
  ),
];

pub async fn github(method: Method, body: Bytes) -> Response {
  speak(GITHUB, &OF_GITHUB, &method, &body)
}

/// Whoever comes in here has signed in.
pub fn figma(method: &Method, body: &[u8]) -> Response {
  speak(FIGMA, &OF_FIGMA, method, body)
}

/// As much of the protocol as a server needs that keeps nothing and tells nothing by itself.
fn speak(name: &str, offers: &[Offer], method: &Method, body: &[u8]) -> Response {
  if method != Method::POST {
    return StatusCode::METHOD_NOT_ALLOWED.into_response();
  }
  let message: Value = serde_json::from_slice(body).unwrap_or_default();
  if message["id"].is_null() {
    return StatusCode::ACCEPTED.into_response();
  }
  let params = &message["params"];
  let result = match message["method"].as_str().unwrap_or_default() {
    "initialize" => Ok(json!({
      "protocolVersion": "2025-11-25", "capabilities": {"tools": {}}, "serverInfo": {"name": name, "version": "1"},
    })),
    "ping" => Ok(json!({})),
    "tools/list" => Ok(json!({"tools": offers.iter().map(described).collect::<Vec<_>>()})),
    "tools/call" => {
      let offer = offers.iter().find(|offer| params["name"] == offer.name);
      offer
        .map(|offer| run(offer, &params["arguments"]))
        .ok_or("There is no such tool")
    }
    _ => Err("Method not found"),
  };
  let (part, said) = match result {
    Ok(result) => ("result", result),
    Err(why) => ("error", json!({"code": -32601, "message": why})),
  };
  answered(
    StatusCode::OK,
    &json!({"jsonrpc": "2.0", "id": message["id"], part: said}),
  )
}

fn described(offer: &Offer) -> Value {
  let fields = offer.needs.iter().chain(offer.may_have);
  let fields: serde_json::Map<_, _> = fields.map(|&field| (field.into(), json!({"type": "string"}))).collect();
  json!({
    "name": offer.name,
    "description": offer.does,
    "inputSchema": {"type": "object", "properties": fields, "required": offer.needs},
  })
}

fn run(offer: &Offer, arguments: &Value) -> Value {
  let said = |text: String, failed: bool| json!({"content": [{"type": "text", "text": text}], "isError": failed});
  if let Some(missing) = offer.needs.iter().find(|&&field| !arguments[field].is_string()) {
    return said(format!("`{missing}` is missing."), true);
  }
  let text = |field: &str| arguments[field].as_str().unwrap_or_default().to_owned();
  let answer = match offer.name {
    "list_issues" => "#41 The last row of a CSV file is missing (open)\n#38 Times in summer are an hour off (open)\n\
                      #35 Say in which line a file is wrong (open)"
      .into(),
    "create_issue" => format!("Opened #42 in {}: {}", text("repo"), text("title")),
    "get_design_context" => format!(
      "The frame `{}` is 390 wide. It has a heading, a search field and a list of departures with the time on the right.",
      text("frame")
    ),
    other => format!("`{other}` did what it does. Nothing was sent anywhere: this is a server to practise with."),
  };
  said(answer, false)
}
