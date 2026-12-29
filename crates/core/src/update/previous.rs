use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::FOLDER;

pub const VERSIONS: &str = "https://github.com/ivanzaida/simpleharness/releases";

const PREVIOUS: &str = "previous";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Package {
  pub file: PathBuf,
  /// The SHA-256 that the signed release names for it.
  pub digest: String,
}

/// Of the two versions nothing is thrown away: the newer one may start and still be of no use.
pub(super) fn keeps(data: &Path, package: &Package, from: &Version, to: &Version) -> io::Result<()> {
  let folder = data.join(FOLDER).join(PREVIOUS);
  fs::create_dir_all(&folder)?;
  let (kept, new) = (kept(data, to), folder.join("new"));
  fs::copy(&package.file, &new)?;
  if digest_of(&new)? != package.digest {
    fs::remove_file(new)?;
    return Err(io::Error::new(io::ErrorKind::InvalidData, "it is damaged"));
  }
  fs::write(digest_beside(&kept), &package.digest)?;
  fs::rename(new, kept)?;
  let stay = [from, to].map(name_of);
  for old in fs::read_dir(folder)?.flatten() {
    let name = old.file_name();
    if !stay.iter().any(|stays| name.to_string_lossy().starts_with(stays)) {
      let _ = fs::remove_file(old.path());
    }
  }
  Ok(())
}

/// One that is not what was signed goes, so that nobody opens it.
pub fn is_kept(data: &Path, version: &Version) -> bool {
  let kept = kept(data, version);
  let Ok(digest) = digest_of(&kept) else {
    return false;
  };
  let is_whole = fs::read_to_string(digest_beside(&kept)).is_ok_and(|named| named == digest);
  if !is_whole {
    tracing::warn!(package = %kept.display(), "a package is not what its release names");
    let _ = fs::remove_file(kept);
  }
  is_whole
}

fn kept(data: &Path, version: &Version) -> PathBuf {
  data.join(FOLDER).join(PREVIOUS).join(name_of(version))
}

fn name_of(version: &Version) -> String {
  format!("simpleharness-{version}-x64.msi")
}

fn digest_beside(package: &Path) -> PathBuf {
  package.with_added_extension("sha256")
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
    assert!(!is_kept(data, &TWO), "there is none");
    let keep = || keeps(data, &package, &ONE, &TWO).unwrap();
    for changed in 0..holds.len() {
      keep();
      assert!(is_kept(data, &TWO));
      let mut other = holds.to_vec();
      other[changed] ^= 1;
      fs::write(kept(data, &TWO), other).unwrap();
      assert!(!is_kept(data, &TWO), "byte {changed}");
      assert!(!kept(data, &TWO).exists());
    }
    for other in [&holds[1..], b"the package of 1.0.2.", b""] {
      keep();
      fs::write(kept(data, &TWO), other).unwrap();
      assert!(!is_kept(data, &TWO));
    }
    keep();
    fs::remove_file(digest_beside(&kept(data, &TWO))).unwrap();
    assert!(!is_kept(data, &TWO), "nobody says what it has to be");
  }

  #[test]
  fn update_takes_no_other_version_for_the_way_back() {
    let data = tempfile::tempdir().unwrap();
    let data = data.path();
    let package = downloaded(data, b"the package of 1.0.1");
    keeps(data, &package, &Version::new(1, 0, 0), &ONE).unwrap();
    assert!(is_kept(data, &ONE) && !is_kept(data, &TWO));
    fs::copy(kept(data, &ONE), kept(data, &TWO)).unwrap();
    assert!(!is_kept(data, &TWO));
    let package = downloaded(data, b"the package of 1.0.2");
    keeps(data, &package, &ONE, &TWO).unwrap();
    fs::copy(kept(data, &ONE), kept(data, &TWO)).unwrap();
    assert!(!is_kept(data, &TWO));
  }

  #[test]
  fn update_keeps_the_packages_of_two_versions_and_none_that_is_damaged() {
    let data = tempfile::tempdir().unwrap();
    let data = data.path();
    let three = Version::new(1, 0, 3);
    for (from, to) in [(&ONE, &TWO), (&TWO, &three)] {
      let package = downloaded(data, to.to_string().as_bytes());
      keeps(data, &package, from, to).unwrap();
    }
    assert!(is_kept(data, &TWO) && is_kept(data, &three));
    let four = Version::new(1, 0, 4);
    let package = downloaded(data, b"the package of 1.0.4");
    fs::write(&package.file, "damaged since").unwrap();
    assert!(keeps(data, &package, &three, &four).is_err());
    assert!(!is_kept(data, &four) && is_kept(data, &TWO) && is_kept(data, &three));
    let package = downloaded(data, b"the package of 1.0.4");
    keeps(data, &package, &three, &four).unwrap();
    assert!(!is_kept(data, &TWO) && is_kept(data, &three) && is_kept(data, &four));
    assert_eq!(fs::read_dir(data.join(FOLDER).join(PREVIOUS)).unwrap().count(), 4);
  }
}
