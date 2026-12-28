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
pub(super) const PREVIOUS: &str = "previous";

const CANCELLED: u32 = 1602;
const ANOTHER_INSTALLS: u32 = 1618;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
  pub from: String,
  pub to: String,
  pub releases: Vec<Release>,
  pub is_cut: bool,
  #[serde(default)]
  pub ended: Option<u32>,
  #[serde(default)]
  pub why: Option<Told>,
  #[serde(default)]
  pub package: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Became {
  Installed(Changed),
  NotInstalled { version: String, why: Told },
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(super) enum Ended {
  Well,
  With(u32),
  NotBegun(Told),
}

impl Record {
  pub(super) fn keep(&self, folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let new = folder.join("going.new");
    fs::write(&new, serde_json::to_vec(self)?)?;
    fs::rename(new, folder.join(FILE))
  }

  pub(super) fn ended(folder: &Path, how: &Ended) -> io::Result<()> {
    let mut record: Self = serde_json::from_slice(&fs::read(folder.join(FILE))?)?;
    match how {
      Ended::Well => return Ok(()),
      Ended::With(code) => record.ended = Some(*code),
      Ended::NotBegun(why) => record.why = Some(why.clone()),
    }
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
  let mut record: Record = serde_json::from_slice(&fs::read(folder.join(FILE)).ok()?).ok()?;
  let package = record.package.take();
  let became = record.became(folder.join(LOG), version)?;
  if let (Became::Installed(_), Some(package)) = (&became, package)
    && let Err(error) = keep_package(&folder, &package, version)
  {
    // The next update looks for another one of this version, and is not installed if there is none.
    tracing::warn!(%error, "the package of this version is not kept");
  }
  Some(became)
}

pub(super) fn name_of_package(version: &Version) -> String {
  format!("simpleharness-{version}-x64.msi")
}

fn keep_package(folder: &Path, package: &Path, version: &Version) -> io::Result<()> {
  let (folder, new) = (folder.join(PREVIOUS), "new");
  fs::create_dir_all(&folder)?;
  fs::copy(package, folder.join(new))?;
  fs::rename(folder.join(new), folder.join(name_of_package(version)))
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
      package: None,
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
    let package = data.path().join("downloaded.msi");
    fs::write(&package, "the package of 1.0.2").unwrap();
    let kept = Record {
      package: Some(package),
      ..record()
    };
    kept.keep(&folder).unwrap();
    let Some(Became::Installed(changed)) = find(data.path(), &Version::new(1, 0, 2)) else {
      panic!("it is there");
    };
    assert_eq!((&*changed.from, &*changed.to), ("1.0.0", "1.0.2"));
    assert_eq!(changed.releases, record().releases);
    assert!(!changed.is_seen);
    // It is the way back from the version that comes after this one.
    let package = folder.join(PREVIOUS).join("simpleharness-1.0.2-x64.msi");
    assert_eq!(fs::read_to_string(package).unwrap(), "the package of 1.0.2");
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
      Record::ended(&folder, &Ended::With(code)).unwrap();
      assert_eq!(key(data.path()), says);
    }
    record().keep(&folder).unwrap();
    Record::ended(&folder, &Ended::NotBegun(told!("update.window_stays"))).unwrap();
    assert_eq!(key(data.path()), "update.window_stays");
  }
}
