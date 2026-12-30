use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value as Json;
use simpleharness_link::import::{Hurdle, Origin, Program};

use super::entry::{Draft, Entry, Marked, Place, without_variables};
use super::{LARGEST, Seen, yaml};

const PLUGIN: &str = "@deepseek-ai/dsh-mcp-client";
const PATCH: &str = "cordis.patch.yml";
const MOST_FOLDERS: usize = 200;

pub(super) fn look(folder: &Path, seen: &mut Seen) {
  let mut room = yaml::ROOM;
  for profile in folders_in(&folder.join("profiles")) {
    let packages = folders_in(&profile.join("node_modules").join("@local"));
    let mut files = vec![profile.join("cordis.yml"), profile.join(PATCH)];
    files.extend(packages.into_iter().map(|package| package.join(PATCH)));
    let read = files.into_iter().filter_map(|file| {
      let text = seen.text(Program::Dsh, &file, LARGEST)?;
      seen.parsed(Program::Dsh, &file, yaml::read(&text, &mut room))
    });
    let read: Vec<Json> = read.collect();
    let (mut servers, mut off) = (Vec::new(), Vec::new());
    read.iter().for_each(|file| gather(file, &mut servers, &mut off));
    for (id, row) in servers {
      let config = row.get("config").unwrap_or(&Json::Null);
      let name = config.get("serverName").and_then(Json::as_str).or(id).unwrap_or(PLUGIN);
      let origin = Origin {
        program: Program::Dsh,
        project: None,
      };
      let is_on = !id.is_some_and(|id| off.contains(&id));
      seen.add(name, origin, config, |entry| draft(entry, is_on && !is_off(row)));
    }
  }
}

/// The rows of plugins stand below `insert` in a patch, and those of a group below its `config`. A patch switches one off that
/// stands elsewhere by a row with nothing but its `id`.
fn gather<'a>(json: &'a Json, servers: &mut Vec<(Option<&'a str>, &'a Json)>, off: &mut Vec<&'a str>) {
  match json {
    Json::Array(rows) => rows.iter().for_each(|row| gather(row, servers, off)),
    Json::Object(row) => {
      let id = row.get("id").and_then(Json::as_str);
      if row.get("name").and_then(Json::as_str) == Some(PLUGIN) {
        servers.push((id, json));
        return;
      }
      if let Some(id) = id
        && is_off(json)
      {
        off.push(id);
      }
      row.values().for_each(|inner| gather(inner, servers, off));
    }
    _ => {}
  }
}

/// `disabled` can be an expression too, and what that comes to is known to dsh alone.
fn is_off(row: &Json) -> bool {
  row.get("disabled").is_some_and(|off| match off {
    Json::Null => false,
    Json::String(text) => !text.eq_ignore_ascii_case("false"),
    _ => true,
  })
}

fn folders_in(folder: &Path) -> Vec<PathBuf> {
  let entries = fs::read_dir(folder).into_iter().flatten().take(MOST_FOLDERS);
  let mut folders: Vec<PathBuf> = entries
    .filter_map(|entry| Some(entry.ok()?.path()))
    .filter(|path| path.is_dir())
    .collect();
  folders.sort();
  folders
}

fn draft(entry: &Entry, is_on: bool) -> Result<Draft, Hurdle> {
  let mut marked = Marked::default();
  let variable = |name: &str| std::env::var(name).ok();
  let place = match entry.text("transport")?.as_deref() {
    Some("stdio") => Place::Program {
      command: without_variables(&entry.needed("command")?, variable)?,
      arguments: marked.all_expanded(entry.list("args")?, variable)?,
      folder: entry.text("cwd")?,
      environment: entry.pairs("env")?,
    },
    Some("streamable-http") => Place::Web {
      address: marked.expanded(&entry.needed("url")?, variable)?,
      headers: entry.pairs("headers")?,
      client: None,
    },
    Some(_) => return Err(Hurdle::Kind),
    None => return Err(Hurdle::Unreadable),
  };
  Ok(Draft {
    is_on,
    marked,
    seconds: entry
      .number("toolCallTimeoutMs")?
      .map(|milliseconds| milliseconds / 1000.0),
    place,
  })
}
