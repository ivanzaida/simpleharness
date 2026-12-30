use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::FOLDER;
use super::system::PACKAGE_ENDS;

const PREVIOUS: &str = "previous";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Package {
  pub file: PathBuf,
  /// The SHA-256 that the signed release names for it.
  pub digest: String,
}

pub(super) fn keeps(data: &Path, package: &Package, version: &Version) -> io::Result<()> {
  let folder = data.join(FOLDER).join(PREVIOUS);
  fs::create_dir_all(&folder)?;
  let (kept, new) = (kept(data, version), folder.join("new"));
  // The runner before this one may have come this far, and what was downloaded is gone after that.
  if digest_of(&kept).is_ok_and(|digest| digest == package.digest) {
    return Ok(());
  }
  fs::copy(&package.file, &new)?;
  if digest_of(&new)? != package.digest {
    fs::remove_file(new)?;
    return Err(io::Error::new(io::ErrorKind::InvalidData, "it is damaged"));
  }
  fs::rename(new, kept)
}

/// One that is not what was signed goes, so that nobody opens it.
pub fn is_kept(data: &Path, version: &Version, digest: &str) -> bool {
  let Ok(found) = digest_of(&kept(data, version)) else {
    return false;
  };
  if found != digest {
    tracing::warn!(%version, "a package is not what its release names");
    throws_away(data, version);
  }
  found == digest
}

pub fn throws_away(data: &Path, version: &Version) {
  let _ = fs::remove_file(kept(data, version));
}

fn kept(data: &Path, version: &Version) -> PathBuf {
  data.join(FOLDER).join(PREVIOUS).join(name_of(version))
}

fn name_of(version: &Version) -> String {
  format!("simpleharness-{version}{PACKAGE_ENDS}")
}

pub(super) fn digest_of(file: &Path) -> io::Result<String> {
  use io::Read;
  let mut file = File::open(file)?;
  let (mut sum, mut piece) = (Sha256::new(), vec![0; 64 * 1024]);
  loop {
    match file.read(&mut piece)? {
      0 => break,
      read => sum.update(&piece[..read]),
    }
  }
  Ok(sum.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(test)]
mod tests {
  use super::*;

  const ONE: Version = Version::new(1, 0, 1);
  const TWO: Version = Version::new(1, 0, 2);

  fn downloaded(data: &Path, holds: &[u8]) -> Package {
    let file = data.join("downloaded.msi");
    fs::write(&file, holds).unwrap();
    let digest = digest_of(&file).unwrap();
    Package { file, digest }
  }

  #[test]
  fn update_finds_the_package_of_this_version_only_if_no_byte_of_it_has_changed() {
    let data = tempfile::tempdir().unwrap();
    let data = data.path();
    let holds = b"the package of 1.0.2";
    let package = downloaded(data, holds);
    let is_kept = || is_kept(data, &TWO, &package.digest);
    assert!(!is_kept(), "there is none");
    let keep = || keeps(data, &package, &TWO).unwrap();
    for changed in 0..holds.len() {
      keep();
      assert!(is_kept());
      let mut other = holds.to_vec();
      other[changed] ^= 1;
      fs::write(kept(data, &TWO), other).unwrap();
      assert!(!is_kept(), "byte {changed}");
      assert!(!kept(data, &TWO).exists());
    }
    for other in [&holds[1..], b"the package of 1.0.2.", b"the package of 1.0.1", b""] {
      keep();
      fs::write(kept(data, &TWO), other).unwrap();
      assert!(!is_kept());
    }
  }

  #[test]
  fn update_keeps_no_package_that_was_damaged_after_the_download() {
    let data = tempfile::tempdir().unwrap();
    let data = data.path();
    let one = downloaded(data, b"the package of 1.0.1");
    keeps(data, &one, &ONE).unwrap();
    let two = downloaded(data, b"the package of 1.0.2");
    fs::write(&two.file, "damaged since").unwrap();
    assert!(keeps(data, &two, &TWO).is_err());
    assert!(is_kept(data, &ONE, &one.digest) && !kept(data, &TWO).exists());
  }

  #[test]
  fn update_has_its_package_also_if_the_runner_ends_before_that_is_written_down() {
    let data = tempfile::tempdir().unwrap();
    let data = data.path();
    let package = downloaded(data, b"the package of 1.0.2");
    keeps(data, &package, &TWO).unwrap();
    fs::remove_file(&package.file).unwrap();
    keeps(data, &package, &TWO).unwrap();
    assert!(is_kept(data, &TWO, &package.digest));
  }
}
