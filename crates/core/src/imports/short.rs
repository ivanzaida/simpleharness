use serde_json::Value as Json;
use simpleharness_link::server::{ServerPlace, is_shell, may_be_secret};

const STARTERS: [&str; 14] = [
  "bun", "bunx", "deno", "docker", "node", "npm", "npx", "pipx", "pnpm", "python", "python3", "uv", "uvx", "yarn",
];
const SAY_NOTHING: [&str; 6] = ["-y", "--yes", "-q", "--quiet", "-m", "-u"];

pub(super) fn of(place: &ServerPlace) -> String {
  match place {
    ServerPlace::Web { url, .. } => site(url.as_str()).unwrap_or_default(),
    ServerPlace::Program { command, arguments, .. } => program(command, arguments.iter().map(String::as_str)),
  }
}

/// Of the arguments only what a known program starts, for a key can be anywhere.
pub(super) fn of_unusable(json: &Json) -> String {
  let text = |name: &str| json.get(name).and_then(Json::as_str);
  match (text("command"), text("url")) {
    (Some(command), _) => {
      let arguments = json.get("args").and_then(Json::as_array).into_iter().flatten();
      program(command, arguments.filter_map(Json::as_str))
    }
    (None, Some(url)) => site(url).unwrap_or_default(),
    (None, None) => String::new(),
  }
}

fn site(url: &str) -> Option<String> {
  let (_, rest) = url.split_once("://")?;
  let host = rest.split(['/', '?', '#', '\\']).next()?;
  let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
  (!may_be_secret(host)).then(|| host.to_owned())
}

fn program<'a>(command: &'a str, mut arguments: impl Iterator<Item = &'a str>) -> String {
  let first = command.split_whitespace().next().unwrap_or(command);
  // The folders of a path can have spaces as well.
  let is_line = !first.contains(['/', '\\'])
    || command
      .split_whitespace()
      .any(|word| word.starts_with('-') || word.contains("://"));
  let mut name = match may_be_secret(command) && is_line {
    true => file_name(first),
    false => file_name(command),
  };
  if is_shell(name) {
    match arguments.next() {
      Some("/c" | "/C") => match arguments.next() {
        Some(inner) if !inner.contains(char::is_whitespace) && !may_be_secret(inner) => name = file_name(inner),
        _ => return name.to_owned(),
      },
      _ => return name.to_owned(),
    }
  }
  let what = STARTERS
    .contains(&&*name.to_lowercase())
    .then(|| arguments.find(|argument| !SAY_NOTHING.contains(argument)))
    .flatten()
    .filter(|what| !what.starts_with('-') && !what.contains(['=', ' ']) && !what.contains("://"))
    .map(plain)
    .filter(|what| !may_be_secret(what));
  match what {
    Some(what) => format!("{name} {what}"),
    None => name.to_owned(),
  }
}

fn file_name(command: &str) -> &str {
  let name = command.rsplit(['/', '\\']).next().unwrap_or(command);
  let ends = [".exe", ".cmd", ".bat"];
  let end = ends.iter().find(|end| name.to_lowercase().ends_with(*end));
  end.and_then(|end| name.get(..name.len() - end.len())).unwrap_or(name)
}

fn plain(what: &str) -> &str {
  let is_path = what.contains('\\') || what.starts_with(['/', '.']) || !what.starts_with('@') && what.contains('/');
  if is_path {
    return what.rsplit(['/', '\\']).next().unwrap_or(what);
  }
  // The `@` of `@playwright/mcp@latest` that comes first is no version.
  match what.rfind('@') {
    Some(at) if at > 0 => &what[..at],
    _ => what,
  }
}

#[cfg(test)]
mod tests {
  use serde_json::json;

  use super::of_unusable;

  #[test]
  fn places_are_short_and_hold_no_secret() {
    for (json, expected) in [
      (json!({"url": "https://mcp.figma.com/mcp?key=abc"}), "mcp.figma.com"),
      (json!({"url": "https://me:abc@API.example:8443/x"}), "API.example:8443"),
      (json!({"url": "https://${HOST}/mcp"}), "${HOST}"),
      (json!({"url": "nonsense"}), ""),
      (
        json!({"command": "npx", "args": ["-y", "@playwright/mcp@latest", "--headless"]}),
        "npx @playwright/mcp",
      ),
      (
        json!({"command": "cmd", "args": ["/c", "npx", "-y", "some-mcp"]}),
        "npx some-mcp",
      ),
      (
        json!({"command": r"C:\bin\uvx.exe", "args": ["postgres-mcp", "abc"]}),
        "uvx postgres-mcp",
      ),
      (
        json!({"command": "node", "args": [r"D:\ferries\server.js"]}),
        "node server.js",
      ),
      (json!({"command": "my-server", "args": ["abc"]}), "my-server"),
      (json!({"command": "npx", "args": ["--key", "abc", "some-mcp"]}), "npx"),
      (json!({"command": "npx", "args": ["sk-0123456789abc"]}), "npx"),
      (json!({"command": "cmd", "args": ["/c", "npx x --key abc"]}), "cmd"),
      (json!({"command": "cmd", "args": ["/c", "(locked:0a)"]}), "cmd"),
      (json!({"command": "npx x https://a.example/b --token abc"}), "npx"),
      (
        json!({"command": "/opt/tides-0123456789abcdef0123"}),
        "tides-0123456789abcdef0123",
      ),
      (json!({"command": "/bin/npx x --token abc/def"}), "npx"),
      (
        json!({"command": r"C:\Program Files\tides-0123456789abcdef0123\tides.exe"}),
        "tides",
      ),
      (json!(7), ""),
    ] {
      assert_eq!(of_unusable(&json), expected);
    }
  }
}
