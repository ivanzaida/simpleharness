use std::collections::HashMap;

use rusqlite::{Connection, Transaction, params};
use simpleharness_link::chat::ChatId;
use simpleharness_link::server::Switches;

use super::database::sql;
use super::{ChatError, Chats};

pub(crate) const TABLES: &str = "
  -- The MCP servers that the person has switched for one chat alone. All others are as the settings have them.
  CREATE TABLE chat_servers (
    chat INTEGER NOT NULL REFERENCES chats ON DELETE CASCADE,
    server TEXT NOT NULL,
    is_on INTEGER NOT NULL,
    PRIMARY KEY (chat, server)
  ) STRICT;
";

type Row = (i64, String, bool);

/// What a change of the settings does to the switches of all chats.
#[derive(Clone, Debug, Default)]
pub(crate) struct Moved {
  forgotten: Vec<String>,
  renamed: Option<(String, String)>,
}

impl Moved {
  pub fn forgets(server: &str) -> Self {
    Self {
      forgotten: vec![server.to_owned()],
      renamed: None,
    }
  }

  pub fn forgets_both(old: &str, new: &str) -> Self {
    Self {
      forgotten: vec![old.to_owned(), new.to_owned()],
      renamed: None,
    }
  }

  pub fn renames(old: &str, new: &str) -> Self {
    Self {
      // Of a server that had this name before.
      forgotten: vec![new.to_owned()],
      renamed: Some((old.to_owned(), new.to_owned())),
    }
  }

  pub fn is_nothing(&self) -> bool {
    self.forgotten.is_empty() && self.renamed.is_none()
  }

  /// Gives back what [`Self::undo`] needs.
  pub fn make(&self, change: &Transaction) -> rusqlite::Result<Vec<Row>> {
    let mut before = Vec::new();
    for server in self.names() {
      let mut find = change.prepare("SELECT chat, server, is_on FROM chat_servers WHERE server = ?")?;
      let found = find.query_map([server], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
      before.extend(found.collect::<rusqlite::Result<Vec<_>>>()?);
    }
    for server in &self.forgotten {
      change.execute("DELETE FROM chat_servers WHERE server = ?", [server])?;
    }
    if let Some((old, new)) = &self.renamed {
      change.execute("UPDATE chat_servers SET server = ? WHERE server = ?", [new, old])?;
    }
    Ok(before)
  }

  pub fn undo(&self, change: &Transaction, before: &[Row]) -> rusqlite::Result<()> {
    for server in self.names() {
      change.execute("DELETE FROM chat_servers WHERE server = ?", [server])?;
    }
    for (chat, server, is_on) in before {
      // A chat can have been deleted meanwhile.
      let add = "INSERT OR REPLACE INTO chat_servers SELECT id, ?, ? FROM chats WHERE id = ?";
      change.execute(add, params![server, is_on, chat])?;
    }
    Ok(())
  }

  fn names(&self) -> impl Iterator<Item = &String> {
    self.forgotten.iter().chain(self.renamed.iter().map(|(old, _)| old))
  }
}

pub(super) fn put(change: &Transaction, chat: ChatId, switches: &Switches) -> rusqlite::Result<Option<ChatId>> {
  for (server, is_on) in switches {
    let put = "INSERT OR REPLACE INTO chat_servers SELECT id, ?, ? FROM chats WHERE id = ?";
    if change.execute(put, params![server, is_on, sql(chat)])? == 0 {
      return Ok(None);
    }
  }
  Ok(Some(chat))
}

fn all(look: &Connection) -> rusqlite::Result<HashMap<ChatId, Switches>> {
  let mut find = look.prepare("SELECT chat, server, is_on FROM chat_servers")?;
  let mut rows = find.query([])?;
  let mut all: HashMap<ChatId, Switches> = HashMap::new();
  while let Some(row) = rows.next()? {
    let chat = row.get::<_, i64>(0)?.unsigned_abs();
    all.entry(chat).or_default().insert(row.get(1)?, row.get(2)?);
  }
  Ok(all)
}

impl Chats {
  /// Only saves it. Whoever offers the tools of this chat has to be told too.
  pub async fn switch_server(&self, id: ChatId, server: &str, on: bool) -> Result<(), ChatError> {
    let switches = Switches::from([(server.to_owned(), on)]);
    let switch = self.list.write(move |change| put(change, id, &switches));
    switch.await.map(drop)
  }

  pub(crate) async fn switched(&self) -> Result<HashMap<ChatId, Switches>, ChatError> {
    Ok(self.store.read(all).await?)
  }
}
