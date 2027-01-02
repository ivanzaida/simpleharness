use rusqlite::{OptionalExtension, params};
use serde::de::DeserializeOwned;

use crate::store::{Store, StoreError};

pub(crate) const TABLES: &str = "
  CREATE TABLE remembered (
    name TEXT PRIMARY KEY,
    -- JSON.
    value TEXT NOT NULL
  ) STRICT, WITHOUT ROWID;
";

pub async fn keep(store: &Store, name: &str, json: String) -> Result<(), StoreError> {
  let (keep, name) = ("INSERT OR REPLACE INTO remembered VALUES (?, ?)", name.to_owned());
  let kept = store.write(move |change| change.execute(keep, params![name, json]));
  kept.await.map(drop)
}

/// `None` also if it can no longer be read.
pub async fn find<T: DeserializeOwned>(store: &Store, name: &str) -> Result<Option<T>, StoreError> {
  let (find, name) = ("SELECT value FROM remembered WHERE name = ?", name.to_owned());
  let found = store.read(move |look| look.query_row(find, [name], |row| row.get::<_, String>(0)).optional());
  let found = found.await?;
  Ok(found.and_then(|json| serde_json::from_str(&json).ok()))
}

pub async fn forget_all_that_begin_with(store: &Store, name: &str) -> Result<(), StoreError> {
  let (forget, name) = (
    "DELETE FROM remembered WHERE substr(name, 1, length(?1)) = ?1",
    name.to_owned(),
  );
  let forgotten = store.write(move |change| change.execute(forget, [name]));
  forgotten.await.map(drop)
}
