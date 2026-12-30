use std::path::{Path, PathBuf};

use serde_json::Value as Json;
use simpleharness_link::import::{Hurdle, Origin, Program};

use super::entry::{Draft, Entry, Place, expanded, with_defaults};
use super::{LARGEST, LARGEST_OF_CLAUDE, Seen, folder_name};

const SERVERS: &str = "mcpServers";

pub(super) fn file_in(folder: &Path) -> PathBuf {
  folder.join(".claude.json")
}

pub(super) fn look(file: &Path, projects: &[String], seen: &mut Seen) {
  let text = seen.text(Program::ClaudeCode, file, LARGEST_OF_CLAUDE);
  let all = text.and_then(|text| {
    let json = serde_json::from_str(&text).ok().filter(Json::is_object);
    seen.parsed(Program::ClaudeCode, file, json)
  });
  let all = all.unwrap_or_default();
  add_all(&all, None, &[], seen);
  let known = all.get("projects").and_then(Json::as_object);
  for (folder, project) in known.into_iter().flatten() {
    add_all(project, Some(folder), &names(project, "disabledMcpServers"), seen);
  }
  for folder in projects {
    let file = Path::new(folder).join(".mcp.json");
    let Some(text) = seen.text(Program::ClaudeCode, &file, LARGEST) else {
      continue;
    };
    let json = serde_json::from_str(&text).ok().filter(Json::is_object);
    let Some(json) = seen.parsed(Program::ClaudeCode, &file, json) else {
      continue;
    };
    let mut of_it = known
      .into_iter()
      .flatten()
      .filter(|(other, _)| is_same_folder(other, folder));
    let off = of_it.next().map(|(_, project)| {
      let mut off = names(project, "disabledMcpjsonServers");
      off.extend(names(project, "disabledMcpServers"));
      off
    });
    add_all(&json, Some(folder), &off.unwrap_or_default(), seen);
  }
}

fn add_all(json: &Json, folder: Option<&str>, off: &[String], seen: &mut Seen) {
  let servers = json.get(SERVERS).and_then(Json::as_object);
  for (name, server) in servers.into_iter().flatten() {
    let origin = Origin {
      program: Program::ClaudeCode,
      project: folder.map(folder_name),
    };
    let is_on = !off.contains(name);
    seen.add(name, origin, server, |entry| draft(entry, folder, is_on));
  }
}

fn names(project: &Json, list: &str) -> Vec<String> {
  let names = project.get(list).and_then(Json::as_array).into_iter().flatten();
  names.filter_map(Json::as_str).map(str::to_owned).collect()
}

fn is_same_folder(one: &str, other: &str) -> bool {
  let plain = |folder: &str| {
    let folder = folder.replace('\\', "/");
    let folder = folder.trim_end_matches('/');
    match cfg!(windows) {
      true => folder.to_lowercase(),
      false => folder.to_owned(),
    }
  };
  plain(one) == plain(other)
}

fn draft(entry: &Entry, folder: Option<&str>, is_on: bool) -> Result<Draft, Hurdle> {
  let kind = entry.text("type")?;
  let variable = |name: &str| std::env::var(name).ok();
  let filled = |pairs: Vec<(String, String)>| {
    let filled = pairs
      .into_iter()
      .map(|(name, value)| (name, with_defaults(&value, variable)));
    filled.collect::<Vec<_>>()
  };
  let place = match (kind.as_deref(), entry.text("command")?) {
    (None | Some("stdio"), Some(command)) => {
      let arguments = entry.list("args")?.into_iter().map(|text| expanded(&text, variable));
      Place::Program {
        command: expanded(&command, variable)?,
        arguments: arguments.collect::<Result<_, _>>()?,
        folder: folder.map(str::to_owned),
        environment: filled(entry.pairs("env")?),
      }
    }
    (Some("http" | "streamable-http"), _) => {
      if entry.has("headersHelper") {
        return Err(Hurdle::Kind);
      }
      let sign_in = entry.inner("oauth")?;
      let client = match &sign_in {
        Some(sign_in) => sign_in.client("clientId", "clientSecret", |own| {
          let scopes = own.text("scopes")?.unwrap_or_default();
          Ok(scopes.split_whitespace().map(str::to_owned).collect())
        })?,
        None => None,
      };
      Place::Web {
        address: expanded(&entry.needed("url")?, variable)?,
        headers: filled(entry.pairs("headers")?),
        client,
      }
    }
    (None | Some("stdio"), None) => return Err(Hurdle::Unreadable),
    (Some(_), _) => return Err(Hurdle::Kind),
  };
  Ok(Draft {
    is_on,
    seconds: entry.number("timeout")?.map(|milliseconds| milliseconds / 1000.0),
    place,
  })
}
