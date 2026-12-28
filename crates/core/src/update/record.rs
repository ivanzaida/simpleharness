//! What a runner writes down before the installer starts, for the next one, which can be of either version.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use semver::Version;
use serde::{Deserialize, Serialize};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::update::{Changed, Release};

use super::FOLDER;

const FILE: &str = "going.json";
pub(super) const LOG: &str = "install.log";

const CANCELLED: u32 = 1602;
const ANOTHER_INSTALLS: u32 = 1618;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
  pub from: String,
  pub to: String,
  pub releases: Vec<Release>,
  pub is_cut: bool,
  /// What the installer said when it did not end well.
  #[serde(default)]
  pub ended: Option<u32>,
  #[serde(default)]
  pub why: Option<Told>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Became {
  Installed(Changed),
  NotInstalled { version: String, why: Told },
}

impl Record {
  pub(super) fn keep(&self, folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let new = folder.join("going.new");
    fs::write(&new, serde_json::to_vec(self)?)?;
    fs::rename(new, folder.join(FILE))
  }

  #[cfg(any(windows, test))]
  pub(super) fn ended_with(folder: &Path, code: u32) -> io::Result<()> {
    let mut record: Self = serde_json::from_slice(&fs::read(folder.join(FILE))?)?;
    record.ended = Some(code);
    record.keep(folder)
  }

  fn became(self, log: PathBuf, version: &Version) -> Option<Became> {
    let is = |other: &str| Version::parse(other).is_ok_and(|other| other == *version);
    if is(&self.to) {
      return Some(Became::Installed(Changed {
        from: self.from,
        to: self.to,
        releases: self.releases,
        is_cut: self.is_cut,
        is_seen: false,
      }));
    }
    if !is(&self.from) {
      return None;
    }
    let why = self.why.unwrap_or_else(|| match self.ended {
      Some(CANCELLED) => told!("update.cancelled"),
      Some(ANOTHER_INSTALLS) => told!("update.another_installs"),
      Some(code) => told!(
        "update.installer_ended",
        code = code.to_string(),
        log = log.display().to_string()
      ),
      None => told!("update.broken_off"),
    });
    Some(Became::NotInstalled { version: self.to, why })
  }
}

/// The record stays until [`forget`].
pub fn find(data: &Path, version: &Version) -> Option<Became> {
  let folder = data.join(FOLDER);
  let record: Record = serde_json::from_slice(&fs::read(folder.join(FILE)).ok()?).ok()?;
  record.became(folder.join(LOG), version)
}

pub fn forget(data: &Path) {
  let _ = fs::remove_file(data.join(FOLDER).join(FILE));
}

#[cfg(test)]
mod tests {
  use super::*;

  fn record() -> Record {
    Record {
      from: "1.0.0".into(),
      to: "1.0.2".into(),
      releases: vec![Release {
        version: "1.0.2".into(),
        published: Some(1),
        notes: "It is faster.".into(),
      }],
      is_cut: false,
      ended: None,
      why: None,
    }
  }

  fn key(data: &Path) -> String {
    match find(data, &Version::new(1, 0, 0)) {
      Some(Became::NotInstalled { version, why }) if version == "1.0.2" => why.key,
      other => panic!("{other:?}"),
    }
  }

  #[test]
  fn update_that_was_installed_says_what_has_changed() {
    let data = tempfile::tempdir().unwrap();
    let folder = data.path().join(FOLDER);
    record().keep(&folder).unwrap();
    let Some(Became::Installed(changed)) = find(data.path(), &Version::new(1, 0, 2)) else {
      panic!("it is there");
    };
    assert_eq!((&*changed.from, &*changed.to), ("1.0.0", "1.0.2"));
    assert_eq!(changed.releases, record().releases);
    assert!(!changed.is_seen);
    assert_eq!(find(data.path(), &Version::new(2, 0, 0)), None);
    forget(data.path());
    assert_eq!(find(data.path(), &Version::new(1, 0, 2)), None);
  }

  #[test]
  fn update_that_was_not_installed_says_why() {
    let data = tempfile::tempdir().unwrap();
    let folder = data.path().join(FOLDER);
    record().keep(&folder).unwrap();
    assert_eq!(key(data.path()), "update.broken_off");
    for (code, says) in [
      (1602, "update.cancelled"),
      (1618, "update.another_installs"),
      (1603, "update.installer_ended"),
    ] {
      Record::ended_with(&folder, code).unwrap();
      assert_eq!(key(data.path()), says);
    }
    let why = Some(told!("update.window_stays"));
    Record { why, ..record() }.keep(&folder).unwrap();
    assert_eq!(key(data.path()), "update.window_stays");
  }
}
