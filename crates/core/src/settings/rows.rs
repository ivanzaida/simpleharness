//! What another version has saved and this one does not know stays as it is, also when the rest of its row is changed.

use std::collections::BTreeMap;

use rusqlite::{Connection, Transaction, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use simpleharness_link::approval::Mode;

use super::{Account, General, KeptSecret, Project, Settings};
use crate::accounts::is_id;
use crate::mcp::Server;

const GENERAL: &str = "general";
const ACCOUNT: &str = "account";
const SERVER: &str = "server";
const SERVER_MARK: &str = "server_mark";
const PROJECT: &str = "project";
const SECRET: &str = "secret";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rows(BTreeMap<(String, String), Row>);

#[derive(Clone, Debug, PartialEq)]
struct Row {
  place: i64,
  value: String,
}

impl Rows {
  pub fn load(look: &Connection) -> rusqlite::Result<Self> {
    let mut rows = look.prepare("SELECT kind, id, place, value FROM setting")?;
    let rows = rows.query_map([], |row| {
      let (place, value) = (row.get(2)?, row.get(3)?);
      Ok(((row.get(0)?, row.get(1)?), Row { place, value }))
    })?;
    rows.collect::<Result<_, _>>().map(Self)
  }

  pub fn save(&self, before: &Self, change: &Transaction) -> rusqlite::Result<()> {
    for (kind, id) in before.0.keys().filter(|row| !self.0.contains_key(row)) {
      change.execute("DELETE FROM setting WHERE kind = ? AND id = ?", params![kind, id])?;
    }
    for (name, row) in self.0.iter().filter(|(name, row)| before.0.get(name) != Some(row)) {
      let (kind, id) = name;
      change.execute(
        "INSERT OR REPLACE INTO setting (kind, id, place, value) VALUES (?, ?, ?, ?)",
        params![kind, id, row.place, row.value],
      )?;
    }
    Ok(())
  }

  pub fn settings(&self) -> Settings {
    let general = self.of(GENERAL).into_iter();
    let general = general.map(|(name, value)| (name, serde_json::from_str(&value).unwrap_or_default()));
    let mut general: Map<String, Value> = general.collect();
    // Only an absent preference means Autopilot. An unreadable one must never grant it.
    if let Some(mode) = general.get_mut("mode")
      && Mode::deserialize(&*mode).is_err()
    {
      *mode = json(&Mode::default());
    }
    let general: General = known(general);
    let fallback = match general.mode {
      Mode::Read => Mode::Read,
      Mode::Write | Mode::Autopilot => Mode::default(),
    };
    let projects = self.of(PROJECT).into_iter().map(|(folder, value)| {
      let mut saved: Map<String, Value> =
        serde_json::from_str(&value).unwrap_or_else(|_| Map::from_iter([("mode".into(), json(&fallback))]));
      if let Some(mode) = saved.get_mut("mode")
        && Option::<Mode>::deserialize(&*mode).is_err()
      {
        *mode = json(&fallback);
      }
      Project { folder, ..known(saved) }
    });
    let marks = self.of(SERVER_MARK).into_iter();
    let marks = marks.filter_map(|(name, mark)| Some((name, serde_json::from_str(&mark).ok()?)));
    Settings {
      general,
      // An id names a folder that is made and removed, so it has to be one of ours.
      accounts: self.read(ACCOUNT, |account: &Account, id| {
        account.id == id && (is_id(id) || !account.agent.has_own_folder())
      }),
      servers: self.read(SERVER, |server: &Server, name| server.name == name),
      server_marks: marks.collect(),
      projects: projects.collect(),
      secrets: self.read(SECRET, |secret: &KeptSecret, id| secret.id == id),
    }
  }

  pub fn changed(&self, old: &Settings, new: &Settings) -> Self {
    let mut rows = self.clone();
    let (before, after) = (object(&old.general), object(&new.general));
    for (place, (name, value)) in (0..).zip(after) {
      if before.get(&name) != Some(&value) {
        let value = value.to_string();
        rows.0.insert((GENERAL.into(), name), Row { place, value });
      }
    }
    rows.change(ACCOUNT, &old.accounts, &new.accounts, |account| &account.id);
    rows.change(SERVER, &old.servers, &new.servers, |server| &server.name);
    rows.0.retain(|(kind, _), _| kind != SERVER_MARK);
    let marks = new.server_marks.iter().map(|(name, mark)| {
      let value = json(mark).to_string();
      ((SERVER_MARK.to_owned(), name.clone()), Row { place: 0, value })
    });
    rows.0.extend(marks);
    rows.change(PROJECT, &old.projects, &new.projects, |project| &project.folder);
    rows.change(SECRET, &old.secrets, &new.secrets, |secret| &secret.id);
    rows
  }

  /// Also one that this version cannot read.
  pub fn has_server(&self, name: &str) -> bool {
    self.0.contains_key(&(SERVER.into(), name.into()))
  }

  /// Also of those that this version cannot read.
  pub fn accounts(&self) -> Vec<String> {
    self.of(ACCOUNT).into_iter().map(|(id, _)| id).collect()
  }

  fn of(&self, kind: &str) -> Vec<(String, String)> {
    let mut rows: Vec<_> = self.0.iter().filter(|((of, _), _)| of == kind).collect();
    rows.sort_by_key(|(_, row)| row.place);
    let rows = rows.into_iter();
    rows.map(|((_, id), row)| (id.clone(), row.value.clone())).collect()
  }

  fn read<T: DeserializeOwned>(&self, kind: &str, fits: fn(&T, &str) -> bool) -> Vec<T> {
    let read = |(id, value): (String, String)| {
      let item = serde_json::from_str(&value).ok().filter(|item| fits(item, &id));
      if item.is_none() {
        tracing::warn!(kind, id, "this setting cannot be read and stays as it is");
      }
      item
    };
    self.of(kind).into_iter().filter_map(read).collect()
  }

  fn change<T: Serialize>(&mut self, kind: &str, old: &[T], new: &[T], id_of: fn(&T) -> &String) {
    let is_in = |id: &str, list: &[T]| list.iter().any(|item| id_of(item) == id);
    let rows = self.of(kind);
    let mut wanted = new.iter().enumerate().map(|(at, item)| {
      let id = id_of(item);
      // One that is new in the place of one that is gone is that one, under another name.
      let renamed = || old.get(at).filter(|old| !is_in(id_of(old), new));
      let before = old.iter().find(|old| id_of(old) == id).or_else(renamed);
      let saved = before.and_then(|before| rows.iter().find(|(id, _)| id == id_of(before)));
      let saved = saved.and_then(|(_, saved)| serde_json::from_str(saved).ok());
      let value = match (before, saved) {
        (Some(before), Some(saved)) => merged(&saved, &json(before), json(item)),
        _ => json(item),
      };
      (id.clone(), value.to_string())
    });

    // One that cannot be read keeps its place among the others.
    let mut placed = Vec::new();
    for row in &rows {
      if is_in(&row.0, old) {
        placed.extend(wanted.next());
      } else {
        placed.push(row.clone());
      }
    }
    placed.extend(wanted);
    self.0.retain(|(of, _), _| of != kind);
    let placed = (0..).zip(placed);
    let placed = placed.map(|(place, (id, value))| ((kind.to_owned(), id), Row { place, value }));
    self.0.extend(placed);
  }
}

fn json(value: &impl Serialize) -> Value {
  serde_json::to_value(value).expect("the settings are texts, numbers and lists with names")
}

fn object(value: &impl Serialize) -> Map<String, Value> {
  match json(value) {
    Value::Object(object) => object,
    _ => Map::new(),
  }
}

/// One field that cannot be read costs no other: it has its default.
fn known<T: Default + Serialize + DeserializeOwned>(saved: Map<String, Value>) -> T {
  let mut fields = object(&T::default());
  for (name, value) in saved {
    let before = fields.insert(name.clone(), value);
    if T::deserialize(Value::Object(fields.clone())).is_err() {
      match before {
        Some(before) => fields.insert(name, before),
        None => fields.remove(&name),
      };
    }
  }
  serde_json::from_value(Value::Object(fields)).unwrap_or_default()
}

/// What `saved` has beyond `old` is unknown to this version, and stays.
fn merged(saved: &Value, old: &Value, new: Value) -> Value {
  match (saved, old, new) {
    (_, old, new) if *old == new => saved.clone(),
    (Value::Object(saved), Value::Object(old), Value::Object(mut new)) => {
      for (name, saved) in saved {
        match (old.get(name), new.get_mut(name)) {
          (Some(old), Some(new)) => *new = merged(saved, old, new.take()),
          (None, None) => {
            new.insert(name.clone(), saved.clone());
          }
          _ => {}
        }
      }
      Value::Object(new)
    }
    (_, _, new) => new,
  }
}
