//! All of this is with the app's data and never in a project, so that a repository that was cloned brings no yes with it.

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
    hash TEXT NOT NULL,
    -- Both are JSON. The code is only there to show later what is different.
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

pub(crate) const EACH_VERSION: &str = "
  CREATE TABLE script_yeses (
    -- The higher it is, the later the person has said it.
    number INTEGER PRIMARY KEY AUTOINCREMENT,
    -- As in the table before this one, which had one for each name.
    project TEXT NOT NULL,
    name TEXT NOT NULL,
    hash TEXT NOT NULL,
    uses TEXT NOT NULL,
    code TEXT NOT NULL,
    UNIQUE (project, name, hash)
  ) STRICT;

  -- They have the ends of the lines as they were in the files, and those are made the same now when a command is loaded.
  INSERT INTO script_yeses (project, name, hash, uses, code)
  SELECT project, name, hash, uses, (
    SELECT json_group_array(json_array(value ->> 0, replace(value ->> 1, char(13, 10), char(10)))) FROM json_each(code)
  )
  FROM script_allowed WHERE json_valid(code);
  DROP TABLE script_allowed;
";

pub(crate) const SECRETS: &str = "
  -- For commands of the person's own, which are allowed for all projects: the secrets of each are allowed for itself.
  CREATE TABLE script_secrets (
    project TEXT NOT NULL,
    name TEXT NOT NULL,
    -- A list of names in JSON.
    secrets TEXT NOT NULL,
    PRIMARY KEY (project, name)
  ) STRICT;
";

const MOST_VERSIONS_ALLOWED: usize = 20;
pub const MOST_BYTES_KEPT: usize = 1024 * 1024;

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
  pub uses: Uses,
  pub code: Vec<Source>,
}

impl Allowed {
  /// One of the person's own can change its code in peace, for only the person and what they have allowed can write there.
  pub fn holds_for(&self, loaded: &Loaded) -> bool {
    match loaded.whose {
      Whose::Person => !loaded.uses().wants_more_than(&self.uses),
      Whose::Project | Whose::Above(_) => {
        self.code.len() == loaded.code.len() && self.code.iter().all(|file| loaded.code.contains(file))
      }
    }
  }
}

pub struct Trust(Arc<Store>);

impl Trust {
  pub fn new(store: Arc<Store>) -> Self {
    Self(store)
  }

  /// The last one first, like all that come from here.
  pub async fn all_of(&self, owner: &Owner) -> Result<Vec<Allowed>, StoreError> {
    self.all(&owner.project, Some(&owner.name)).await
  }

  pub async fn of_folder(&self, project: Option<&str>) -> Result<Vec<Allowed>, StoreError> {
    self.all(project.unwrap_or_default(), None).await
  }

  async fn all(&self, project: &str, name: Option<&str>) -> Result<Vec<Allowed>, StoreError> {
    let (project, name) = (project.to_owned(), name.map(str::to_owned));
    let read = self.0.read(move |look| {
      let find = "SELECT name, uses, code FROM script_yeses WHERE project = ?1 AND (?2 IS NULL OR name = ?2)
                  ORDER BY name, number DESC";
      let mut find = look.prepare(find)?;
      let mut rows = find.query(params![project, name])?;
      let mut all = Vec::new();
      while let Some(row) = rows.next()? {
        let name: String = row.get(0)?;
        let uses = serde_json::from_str(row.get_ref(1)?.as_str()?);
        let code = serde_json::from_str::<Vec<(String, String)>>(row.get_ref(2)?.as_str()?);
        match (uses, code) {
          (Ok(uses), Ok(code)) => all.push(Allowed {
            name,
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

  /// One of the person's own has only the last yes, for that holds until the command wants more, whatever it was before.
  pub async fn allow(&self, owner: &Owner, loaded: &Loaded) -> Result<(), StoreError> {
    let code: Vec<_> = loaded.code.iter().map(|file| (&file.name, &file.text)).collect();
    let (code, uses) = (json(&code), json(&loaded.uses()));
    let (Owner { project, name }, hash) = (owner.clone(), loaded.hash());
    let most = if project.is_empty() { 1 } else { MOST_VERSIONS_ALLOWED };
    let keep = "INSERT OR REPLACE INTO script_yeses (project, name, hash, uses, code) VALUES (?, ?, ?, ?, ?)";
    let leave = "DELETE FROM script_yeses WHERE project = ?1 AND name = ?2 AND number NOT IN
                 (SELECT number FROM script_yeses WHERE project = ?1 AND name = ?2 ORDER BY number DESC LIMIT ?3)";
    let kept = self.0.write(move |change| {
      change.execute(keep, params![project, name, hash, uses, code])?;
      change.execute(leave, params![project, name, most as u32])
    });
    kept.await.map(drop)
  }

  /// Whether one of the person's own may use what it names in this project too.
  pub async fn has_secrets_in(&self, project: &str, loaded: &Loaded) -> Result<bool, StoreError> {
    let uses = loaded.uses();
    if uses.secrets.is_empty() || loaded.whose != Whose::Person {
      return Ok(true);
    }
    let of = [project.to_owned(), loaded.name.clone()];
    let find = "SELECT secrets FROM script_secrets WHERE project = ? AND name = ?";
    let found = self
      .0
      .read(move |look| look.query_row(find, of, |row| row.get::<_, String>(0)).optional());
    let allowed: Vec<String> = found
      .await?
      .and_then(|names| serde_json::from_str(&names).ok())
      .unwrap_or_default();
    Ok(uses.secrets.iter().all(|secret| allowed.contains(&secret.name)))
  }

  pub async fn allow_secrets_in(&self, project: &str, loaded: &Loaded) -> Result<(), StoreError> {
    if loaded.whose != Whose::Person {
      return Ok(());
    }
    let uses = loaded.uses();
    let names: Vec<_> = uses.secrets.iter().map(|secret| &secret.name).collect();
    let row = [project.to_owned(), loaded.name.clone(), json(&names)];
    let keep = "INSERT OR REPLACE INTO script_secrets VALUES (?, ?, ?)";
    let kept = self.0.write(move |change| change.execute(keep, row));
    kept.await.map(drop)
  }

  pub async fn take_back(&self, owner: &Owner) -> Result<(), StoreError> {
    let Owner { project, name } = owner.clone();
    let removed = self.0.write(move |change| {
      change.execute(
        "DELETE FROM script_yeses WHERE project = ? AND name = ?",
        [&project, &name],
      )?;
      match project.is_empty() {
        true => change.execute("DELETE FROM script_secrets WHERE name = ?", [&name]),
        false => Ok(0),
      }
    });
    removed.await.map(drop)
  }

  /// Once a project has left the settings nobody sees any more what is allowed there.
  pub async fn take_back_all_of(&self, project: &str) -> Result<(), StoreError> {
    let project = project.to_owned();
    let removed = self.0.write(move |change| {
      change.execute("DELETE FROM script_yeses WHERE project = ?", [&project])?;
      change.execute("DELETE FROM script_secrets WHERE project = ?", [&project])
    });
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
      if others as usize + key.len() + value.len() > MOST_BYTES_KEPT {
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

  async fn last(trust: &Trust, owner: &Owner) -> Option<Allowed> {
    trust.all_of(owner).await.unwrap().into_iter().next()
  }

  #[tokio::test]
  async fn script_of_a_project_is_allowed_for_its_code_and_that_project_alone() {
    let (_folder, trust) = trust().await;
    let project = |project: &str| Owner::of(&Whose::Project, project, "tidy");
    let first = loaded(Whose::Project, "a", None, &["docs/**"]);
    let here = project(r"C:\code\ferry-times");
    assert_eq!(last(&trust, &here).await, None);
    trust.allow(&here, &first).await.unwrap();
    let allowed = last(&trust, &here).await.unwrap();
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
      assert_eq!(last(&trust, &other).await, None, "{other:?}");
    }
    trust.take_back(&here).await.unwrap();
    assert_eq!(last(&trust, &here).await, None);
    trust.allow(&here, &first).await.unwrap();
    trust.take_back_all_of(r"C:\code\ferry-times").await.unwrap();
    assert_eq!(last(&trust, &here).await, None);
  }

  #[tokio::test]
  async fn script_of_the_person_is_allowed_until_it_wants_more() {
    let (_folder, trust) = trust().await;
    let own = |text: &str, chat, read: &[&str]| loaded(Whose::Person, text, chat, read);
    let owner = Owner::of(&Whose::Person, r"C:\code\ferry-times", "tidy");
    trust.allow(&owner, &own("a", None, &["docs/**"])).await.unwrap();
    let elsewhere = Owner::of(&Whose::Person, r"C:\code\other", "tidy");
    let allowed = last(&trust, &elsewhere).await.unwrap();
    assert!(allowed.holds_for(&own("b", None, &["docs/**"])));
    assert!(allowed.holds_for(&own("b", None, &[])));
    assert!(!allowed.holds_for(&own("a", None, &["docs/**", "src/**"])));
    assert!(!allowed.holds_for(&own("a", Some(OfChat::Read), &["docs/**"])));

    let wants_less = own("c", None, &["src/**"]);
    trust.allow(&owner, &wants_less).await.unwrap();
    let all = trust.all_of(&owner).await.unwrap();
    assert!(all.len() == 1 && all[0].holds_for(&wants_less) && !all[0].holds_for(&own("a", None, &["docs/**"])));
  }

  #[tokio::test]
  async fn script_of_a_project_keeps_a_yes_for_each_version_and_not_without_end() {
    let (_folder, trust) = trust().await;
    let owner = |name: &str| Owner::of(&Whose::Project, r"C:\code\ferry-times", name);
    let version = |number: usize| loaded(Whose::Project, &number.to_string(), None, &[]);
    let (tidy, other) = (owner("tidy"), owner("other"));
    trust.allow(&other, &version(0)).await.unwrap();
    for number in 0..=MOST_VERSIONS_ALLOWED {
      trust.allow(&tidy, &version(number)).await.unwrap();
    }
    let holding = async |number: usize| {
      let all = trust.all_of(&tidy).await.unwrap();
      assert_eq!(all.len(), MOST_VERSIONS_ALLOWED);
      all.iter().position(|allowed| allowed.holds_for(&version(number)))
    };
    assert_eq!(
      (holding(0).await, holding(1).await),
      (None, Some(MOST_VERSIONS_ALLOWED - 1))
    );
    // Said once more it is the last one.
    trust.allow(&tidy, &version(1)).await.unwrap();
    assert_eq!(holding(1).await, Some(0));
    trust.allow(&tidy, &version(0)).await.unwrap();
    assert_eq!(
      (holding(0).await, holding(1).await, holding(2).await),
      (Some(0), Some(1), None)
    );

    trust.take_back(&tidy).await.unwrap();
    assert_eq!(last(&trust, &tidy).await, None);
    assert!(last(&trust, &other).await.is_some());
  }

  #[tokio::test]
  async fn script_is_allowed_for_what_was_loaded_whatever_its_lines_end_with() {
    let (_folder, trust) = trust().await;
    let owner = Owner::of(&Whose::Project, "app", "tidy");
    // So `\r\r\n` in a file is loaded.
    let odd = loaded(Whose::Project, "a\r\nb", None, &[]);
    trust.allow(&owner, &odd).await.unwrap();
    let allowed = last(&trust, &owner).await.unwrap();
    assert!(allowed.holds_for(&odd) && allowed.code == odd.code);
    assert!(!allowed.holds_for(&loaded(Whose::Project, "a\nb", None, &[])));
  }

  #[tokio::test]
  async fn script_that_was_allowed_before_there_was_a_yes_for_each_version_is_still_allowed() {
    let (_folder, trust) = trust().await;
    let first = loaded(Whose::Project, "a\nb`\\r\n\\r\\n`\r\nc", None, &["docs/**"]);
    let uses = json(&first.uses());
    let as_before = trust.0.write(move |change| {
      change.execute_batch("DROP TABLE script_yeses; DROP TABLE script_kept")?;
      change.execute_batch(TABLES)?;
      let code = [
        ("tidy.js", "a\r\nb`\\r\n\\r\\n`\r\r\nc"),
        ("lib.js", "export const a = 1;"),
      ];
      let old = "INSERT INTO script_allowed VALUES ('app', 'tidy', 'a hash', ?, ?)";
      change.execute(old, params![uses, json(&code)])?;
      change.execute_batch(EACH_VERSION)
    });
    as_before.await.unwrap();
    let owner = Owner::of(&Whose::Project, "app", "tidy");
    let allowed = last(&trust, &owner).await.unwrap();
    assert!(allowed.holds_for(&first) && allowed.code == first.code);
    trust
      .allow(&owner, &loaded(Whose::Project, "b", None, &[]))
      .await
      .unwrap();
    assert_eq!(trust.all_of(&owner).await.unwrap().len(), 2);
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

    let half = || Some(Json::from("ü".repeat(MOST_BYTES_KEPT / 4 + 100)));
    assert!(trust.keep(&owner, "b", half()).await.unwrap());
    assert!(!trust.keep(&owner, "c", half()).await.unwrap());
    assert_eq!(trust.kept(&owner, "c").await.unwrap(), Json::Null);
    assert!(trust.keep(&owner, "b", half()).await.unwrap(), "in its own place");
    assert!(trust.keep(&other, "b", half()).await.unwrap());
    assert!(trust.keep(&owner, "b", None).await.unwrap());
    assert!(trust.keep(&owner, "c", half()).await.unwrap());
  }
}
