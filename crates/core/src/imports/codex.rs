use std::path::Path;

use serde_json::Value as Json;
use simpleharness_link::import::{Hurdle, Origin, Program};

use super::entry::{Draft, Entry, Marked, Place};
use super::{LARGEST, Seen};

pub(super) fn look(folder: &Path, seen: &mut Seen) {
  let file = folder.join("config.toml");
  let Some(text) = seen.text(Program::Codex, &file, LARGEST) else {
    return;
  };
  let json = toml::from_str::<Json>(&text).ok();
  let Some(json) = seen.parsed(Program::Codex, &file, json) else {
    return;
  };
  let servers = json.get("mcp_servers").and_then(Json::as_object);
  for (name, server) in servers.into_iter().flatten() {
    let origin = Origin {
      program: Program::Codex,
      project: None,
    };
    seen.add(name, origin, server, draft);
  }
}

fn draft(entry: &Entry) -> Result<Draft, Hurdle> {
  let is_elsewhere = entry.text("environment_id")?.is_some_and(|place| place != "local");
  let signs_in_as_codex = entry.text("auth")?.is_some_and(|way| way == "chatgpt");
  if is_elsewhere || signs_in_as_codex || entry.has("http_headers_helper") {
    return Err(Hurdle::Kind);
  }
  let place = match (entry.text("command")?, entry.text("url")?) {
    (Some(command), _) => Place::Program {
      command,
      arguments: entry.list("args")?,
      folder: entry.text("cwd")?,
      environment: entry.pairs("env")?,
    },
    (None, Some(address)) => {
      let mut headers = entry.pairs("http_headers")?;
      let named = entry.pairs("env_http_headers")?.into_iter();
      let mut named: Vec<_> = named
        .map(|(name, variable)| (name, format!("${{{variable}}}")))
        .collect();
      if let Some(variable) = entry.text("bearer_token_env_var")? {
        named.push(("Authorization".into(), format!("Bearer ${{{variable}}}")));
      }
      headers.retain(|(name, _)| !named.iter().any(|(other, _)| other.eq_ignore_ascii_case(name)));
      headers.extend(named);
      let client = match entry.inner("oauth")? {
        Some(own) => own.client("client_id", "client_secret", |_| entry.list("scopes"))?,
        None => None,
      };
      Place::Web {
        address,
        headers,
        client,
      }
    }
    (None, None) => return Err(Hurdle::Unreadable),
  };
  Ok(Draft {
    is_on: entry.is_so("enabled")?.unwrap_or(true),
    marked: Marked::default(),
    seconds: entry.number("tool_timeout_sec")?,
    place,
  })
}
