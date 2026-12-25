//! What the person has allowed for good, and what a command has kept for itself. Both are with the app's data and never in a
//! project: so a repository that was cloned brings no yes with it.

use std::sync::Arc;

use rusqlite::{OptionalExtension, Transaction, params};
use serde_json::Value as Json;
use simpleharness_link::commands::Whose;

use super::engine::Source;
use super::find::Loaded;
use super::uses::Uses;
use crate::store::{Store, StoreError};

pub(crate) const TABLES: &str = "
  CREATE TABLE script_allowed (
    -- Its folder, or empty for one of the person's own.
    project TEXT NOT NULL,
    name TEXT NOT NULL,
    -- Of the command and all that it imports.
    hash TEXT NOT NULL,
    -- Both are JSON: what its manifest named, and the text of each file, to show later what is different.
    uses TEXT NOT NULL,
    code TEXT NOT NULL,
    PRIMARY KEY (project, name)
  ) STRICT;

  CREATE TABLE script_kept (
    project TEXT NOT NULL,
    name TEXT NOT NULL,
    key TEXT NOT NULL,
    -- JSON.
    value TEXT NOT NULL,
    PRIMARY KEY (project, name, key)
  ) STRICT;
";

/// Of one command, in bytes of its keys and values.
pub const MOST_KEPT: usize = 1024 * 1024;

/// One command, for this project or for the person everywhere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owner {
  project: String,
  pub name: String,
}

impl Owner {
  pub fn new(project: Option<&str>, name: &str) -> Self {
    Self {
      project: project.unwrap_or_default().into(),
      name: name.into(),
    }
  }

  pub fn of(whose: &Whose, project: &str, name: &str) -> Self {
    let project = match whose {
      Whose::Person => None,
      Whose::Project | Whose::Above(_) => Some(project),
    };
    Self::new(project, name)
  }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Allowed {
  pub name: String,
  hash: String,
  pub uses: Uses,
  pub code: Vec<Source>,
}

impl Allowed {
  /// One of the person's own can change its code in peace, for only the person and what they have allowed can write there.
  pub fn holds_for(&self, loaded: &Loaded) -> bool {
    match loaded.whose {
      Whose::Person => !loaded.uses().wants_more_than(&self.uses),
      Whose::Project | Whose::Above(_) => self.hash == loaded.hash(),
    }
  }
}

pub struct Trust(Arc<Store>);

impl Trust {
  pub fn new(store: Arc<Store>) -> Self {
    Self(store)
  }

  pub async fn find(&self, owner: &Owner) -> Result<Option<Allowed>, StoreError> {
    let all = self.all(&owner.project).await?;
    Ok(all.into_iter().find(|allowed| allowed.name == owner.name))
  }

  pub async fn of_folder(&self, project: Option<&str>) -> Result<Vec<Allowed>, StoreError> {
    self.all(project.unwrap_or_default()).await
  }

  async fn all(&self, project: &str) -> Result<Vec<Allowed>, StoreError> {
    let project = project.to_owned();
    let read = self.0.read(move |look| {
      let mut find =
        look.prepare("SELECT name, hash, uses, code FROM script_allowed WHERE project = ? ORDER BY name")?;
      let mut rows = find.query([project])?;
      let mut all = Vec::new();
      while let Some(row) = rows.next()? {
        let name: String = row.get(0)?;
        let uses = serde_json::from_str(row.get_ref(2)?.as_str()?);
        let code = serde_json::from_str::<Vec<(String, String)>>(row.get_ref(3)?.as_str()?);
        match (uses, code) {
          (Ok(uses), Ok(code)) => all.push(Allowed {
            name,
            hash: row.get(1)?,
            uses,
            code: code.into_iter().map(|(name, text)| Source { name, text }).collect(),
          }),
          // Then it is asked about again.
          (Err(error), _) | (_, Err(error)) => tracing::error!(%error, "what was allowed of a command cannot be read"),
        }
      }
      Ok(all)
    });
    read.await
  }

  pub async fn allow(&self, owner: &Owner, loaded: &Loaded) -> Result<(), StoreError> {
    let code: Vec<_> = loaded.code.iter().map(|file| (&file.name, &file.text)).collect();
    let (code, uses) = (json(&code), json(&loaded.uses()));
    let (Owner { project, name }, hash) = (owner.clone(), loaded.hash());
    let keep = "INSERT OR REPLACE INTO script_allowed VALUES (?, ?, ?, ?, ?)";
    let kept = self
      .0
      .write(move |change| change.execute(keep, params![project, name, hash, uses, code]));
    kept.await.map(drop)
  }

  pub async fn take_back(&self, owner: &Owner) -> Result<(), StoreError> {
    let Owner { project, name } = owner.clone();
    let remove = "DELETE FROM script_allowed WHERE project = ? AND name = ?";
    let removed = self.0.write(move |change| change.execute(remove, [project, name]));
    removed.await.map(drop)
  }

  /// Once a project has left the settings nobody sees any more what is allowed there.
  pub async fn take_back_all_of(&self, project: &str) -> Result<(), StoreError> {
    let project = project.to_owned();
    let remove = "DELETE FROM script_allowed WHERE project = ?";
    let removed = self.0.write(move |change| change.execute(remove, [project]));
    removed.await.map(drop)
  }

  pub async fn kept(&self, owner: &Owner, key: &str) -> Result<Json, StoreError> {
    let (Owner { project, name }, key) = (owner.clone(), key.to_owned());
    let find = "SELECT value FROM script_kept WHERE project = ? AND name = ? AND key = ?";
    let found = self.0.read(move |look| {
      let found = look.query_row(find, [project, name, key], |row| row.get::<_, String>(0));
      found.optional()
    });
    let found = found.await?.and_then(|value| serde_json::from_str(&value).ok());
    Ok(found.unwrap_or(Json::Null))
  }

  /// `false` if there is no room for it. Without a value the key goes.
  pub async fn keep(&self, owner: &Owner, key: &str, value: Option<Json>) -> Result<bool, StoreError> {
    let (Owner { project, name }, key) = (owner.clone(), key.to_owned());
    let kept = self.0.write(move |change: &Transaction| {
      let remove = "DELETE FROM script_kept WHERE project = ? AND name = ? AND key = ?";
      let Some(value) = value.map(|value| value.to_string()) else {
        change.execute(remove, [&project, &name, &key])?;
        return Ok(true);
      };
      let others = "SELECT coalesce(sum(length(CAST(key AS BLOB)) + length(CAST(value AS BLOB))), 0) FROM script_kept
                    WHERE project = ? AND name = ? AND key <> ?";
      let others: i64 = change.query_row(others, [&project, &name, &key], |row| row.get(0))?;
      if others as usize + key.len() + value.len() > MOST_KEPT {
        return Ok(false);
      }
      let keep = "INSERT OR REPLACE INTO script_kept VALUES (?, ?, ?, ?)";
      change.execute(keep, [project, name, key, value])?;
      Ok(true)
    });
    kept.await
  }
}

fn json(value: &impl serde::Serialize) -> String {
  serde_json::to_string(value).expect("texts and lists of them are always JSON")
}

#[cfg(test)]
mod tests {
  use super::super::manifest::Manifest;
  use super::super::uses::{OfChat, OfProject, Pattern};
  use super::*;

  fn loaded(whose: Whose, text: &str, chat: Option<OfChat>, read: &[&str]) -> Loaded {
    let read = read.iter().map(|pattern| Pattern::new(pattern).unwrap()).collect();
    let project = OfProject {
      read,
      ..OfProject::default()
    };
    let file = |name: &str, text: &str| Source {
      name: name.into(),
      text: text.into(),
    };
    Loaded {
      name: "tidy".into(),
      whose,
      file: "tidy.js".into(),
      code: vec![file("tidy.js", text), file("lib.js", "export const a = 1;")],
      manifest: Some(Manifest {
        uses: Uses {
          chat,
          project: Some(project),
          ..Uses::default()
        },
        ..Manifest::default()
      }),
    }
  }

  async fn trust() -> (tempfile::TempDir, Trust) {
    let folder = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&folder.path().join("a.db")).unwrap());
    (folder, Trust::new(store))
  }

  #[tokio::test]
  async fn script_of_a_project_is_allowed_for_its_code_and_that_project_alone() {
    let (_folder, trust) = trust().await;
    let project = |project: &str| Owner::of(&Whose::Project, project, "tidy");
    let first = loaded(Whose::Project, "a", None, &["docs/**"]);
    let here = project(r"C:\code\ferry-times");
    assert_eq!(trust.find(&here).await.unwrap(), None);
    trust.allow(&here, &first).await.unwrap();
    let allowed = trust.find(&here).await.unwrap().unwrap();
    assert!(allowed.holds_for(&first));
    assert_eq!(allowed.code, first.code);

    assert!(!allowed.holds_for(&loaded(Whose::Project, "b", None, &["docs/**"])));
    let mut imports_another = first.clone();
    imports_another.code[1].text.push(' ');
    assert!(!allowed.holds_for(&imports_another));
    let mut is_moved = first.clone();
    (is_moved.code[0].name, is_moved.code[1].name) = ("lib.js".into(), "tidy.js".into());
    assert!(!allowed.holds_for(&is_moved));

    for other in [
      project(r"C:\code\ferry-times-2"),
      project(r"C:\code"),
      Owner::of(&Whose::Person, r"C:\code\ferry-times", "tidy"),
      Owner::of(&Whose::Project, r"C:\code\ferry-times", "tidy-2"),
    ] {
      assert_eq!(trust.find(&other).await.unwrap(), None, "{other:?}");
    }
    trust.take_back(&here).await.unwrap();
    assert_eq!(trust.find(&here).await.unwrap(), None);
    trust.allow(&here, &first).await.unwrap();
    trust.take_back_all_of(r"C:\code\ferry-times").await.unwrap();
    assert_eq!(trust.find(&here).await.unwrap(), None);
  }

  #[tokio::test]
  async fn script_of_the_person_is_allowed_until_it_wants_more() {
    let (_folder, trust) = trust().await;
    let own = |text: &str, chat, read: &[&str]| loaded(Whose::Person, text, chat, read);
    let owner = Owner::of(&Whose::Person, r"C:\code\ferry-times", "tidy");
    trust.allow(&owner, &own("a", None, &["docs/**"])).await.unwrap();
    let elsewhere = Owner::of(&Whose::Person, r"C:\code\other", "tidy");
    let allowed = trust.find(&elsewhere).await.unwrap().unwrap();
    assert!(allowed.holds_for(&own("b", None, &["docs/**"])));
    assert!(allowed.holds_for(&own("b", None, &[])));
    assert!(!allowed.holds_for(&own("a", None, &["docs/**", "src/**"])));
    assert!(!allowed.holds_for(&own("a", Some(OfChat::Read), &["docs/**"])));
  }

  #[tokio::test]
  async fn script_keeps_things_for_itself_and_not_without_end() {
    let (_folder, trust) = trust().await;
    let owner = Owner::of(&Whose::Project, "app", "tidy");
    let other = Owner::of(&Whose::Project, "app", "standup");
    assert_eq!(trust.kept(&owner, "a").await.unwrap(), Json::Null);
    let value = serde_json::json!({"last": [1, "two", null]});
    assert!(trust.keep(&owner, "a", Some(value.clone())).await.unwrap());
    assert_eq!(trust.kept(&owner, "a").await.unwrap(), value);
    assert_eq!(trust.kept(&other, "a").await.unwrap(), Json::Null);

    let half = || Some(Json::from("ü".repeat(MOST_KEPT / 4 + 100)));
    assert!(trust.keep(&owner, "b", half()).await.unwrap());
    assert!(!trust.keep(&owner, "c", half()).await.unwrap());
    assert_eq!(trust.kept(&owner, "c").await.unwrap(), Json::Null);
    assert!(trust.keep(&owner, "b", half()).await.unwrap(), "in its own place");
    assert!(trust.keep(&other, "b", half()).await.unwrap());
    assert!(trust.keep(&owner, "b", None).await.unwrap());
    assert!(trust.keep(&owner, "c", half()).await.unwrap());
  }
}
