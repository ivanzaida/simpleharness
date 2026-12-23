//! Small things that the runner finds again after its next start, each under a name of its own.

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

/// Puts this in the place of what was there under the name.
pub async fn keep(store: &Store, name: &'static str, json: String) -> Result<(), StoreError> {
  let keep = "INSERT OR REPLACE INTO remembered VALUES (?, ?)";
  let kept = store.write(move |change| change.execute(keep, params![name, json]));
  kept.await.map(drop)
}

/// `None` also if it can no longer be read: nothing in here is worth more than to be made anew.
pub async fn find<T: DeserializeOwned>(store: &Store, name: &'static str) -> Result<Option<T>, StoreError> {
  let find = "SELECT value FROM remembered WHERE name = ?";
  let found = store.read(move |look| look.query_row(find, [name], |row| row.get::<_, String>(0)).optional());
  let found = found.await?;
  Ok(found.and_then(|json| serde_json::from_str(&json).ok()))
}
