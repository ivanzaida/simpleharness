//! Git asks each folder with a `.git` in it what it is at, and so goes wherever that leads. This looks through every folder that
//! git is about to look into, and keeps from it what leads away.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::iter;
use std::path::{Path, PathBuf};
use std::str;

use super::git::{Git, GitError};
use super::repository::{Looked, Repository, blocking};
use crate::tools::path::is_junction;

/// Matches one byte that is not of ASCII. The arguments of a program on Windows can only hold whole letters.
const NO_ASCII: &str = "[! -~]";

#[derive(Default)]
pub struct Index {
  looked_away: Vec<String>,
  kept: Vec<Kept>,
}

struct Kept {
  name: String,
  pathspec: String,
  /// Not for a submodule: that it was fetched is no change of the project.
  is_changed: bool,
}

impl Index {
  /// Of what is below the folder `only`, or of all if that is empty.
  pub async fn read(git: &Git, repository: &Repository, only: &str) -> Result<Self, GitError> {
    let below = format!(":(top,literal){only}");
    let arguments = ["-c", "core.quotePath=true", "ls-files", "-v", "--stage", "--", &below];
    let mut entries = Vec::new();
    let add = |line: &str| entries.extend(Entry::of(line));
    git.each(repository, &arguments, "", add).await?;
    entries.dedup_by(|one, other| one.name == other.name);

    let top = repository.top.clone();
    let mut walk = blocking(move || Walk::among(&top, entries)).await?;
    let mut open = vec![only.to_owned()];
    while !open.is_empty() {
      let unknown;
      (walk, unknown) = blocking(move || {
        let unknown = walk.through(open)?;
        Ok((walk, unknown))
      })
      .await?;
      let ignored = ignored(git, repository, &unknown).await?;
      open = Vec::new();
      for Unknown { folder, leads_away } in unknown {
        match (leads_away, ignored.contains(&folder)) {
          // Git looks into an ignored one, whatever it was told to leave out.
          (Some(error), true) => return Err(error),
          (Some(_), false) => walk.index.kept.push(Kept {
            pathspec: format!(":(top,exclude,literal){folder}"),
            name: folder + "/",
            is_changed: true,
          }),
          (None, true) => {}
          (None, false) => open.push(folder),
        }
      }
    }
    Ok(walk.index)
  }

  pub fn kept_from_git(&self) -> impl Iterator<Item = &str> {
    self.kept.iter().map(|kept| &*kept.pathspec)
  }

  /// `git status` is silent about these.
  pub fn kept_quiet(self) -> impl Iterator<Item = String> {
    let kept = self.kept.into_iter().map(|kept| kept.name);
    self.looked_away.into_iter().chain(kept)
  }

  pub fn changed(self) -> impl Iterator<Item = String> {
    let changed = self.kept.into_iter().filter(|kept| kept.is_changed);
    changed.map(|kept| kept.name)
  }
}

/// Git goes on into those that it neither knows nor ignores.
async fn ignored(git: &Git, repository: &Repository, folders: &[Unknown]) -> Result<HashSet<String>, GitError> {
  let mut ignored = HashSet::new();
  if folders.is_empty() {
    return Ok(ignored);
  }
  let paths: String = folders.iter().map(|unknown| format!("{}\n", unknown.folder)).collect();
  let add = |line: &str| _ = ignored.insert(line.to_owned());
  match git.each(repository, &["check-ignore", "--stdin"], &paths, add).await {
    Ok(()) | Err(GitError::Nothing) => Ok(ignored),
    Err(error) => Err(error),
  }
}

struct Entry {
  name: Vec<u8>,
  is_submodule: bool,
  is_looked_away: bool,
}

impl Entry {
  fn of(line: &str) -> Option<Self> {
    let (about, name) = line.split_once('\t')?;
    let (tag, mode) = about.split_once(' ').unwrap_or((about, ""));
    let is_submodule = mode.starts_with("160000");
    let is_told_so = tag == "S" || tag.starts_with(|letter: char| letter.is_ascii_lowercase());
    (!name.is_empty()).then(|| Self {
      name: unquoted(name),
      is_submodule,
      is_looked_away: is_told_so && !is_submodule,
    })
  }

  /// `None` for one that Windows finds under another name, or not below the project at all. Git itself writes no such entry here,
  /// but looks for it on the disk.
  fn plain_name(&self) -> Option<&str> {
    let is_plain = |part: &str| !part.is_empty() && !part.ends_with(['.', ' ']) && !part.contains(['\\', ':']);
    let name = str::from_utf8(&self.name).ok()?;
    name.split('/').all(is_plain).then_some(name)
  }

  fn kept(&self, is_folder: bool) -> Kept {
    let name = String::from_utf8_lossy(&self.name).into_owned();
    Kept {
      pathspec: exactly(&self.name),
      name: if is_folder { name + "/" } else { name },
      is_changed: !self.is_submodule,
    }
  }
}

/// With `core.quotePath` each byte that is not of ASCII is three digits, and so all of them can be told.
fn unquoted(name: &str) -> Vec<u8> {
  let Some(quoted) = name.strip_prefix('"').and_then(|name| name.strip_suffix('"')) else {
    return name.into();
  };
  let mut bytes = quoted.bytes();
  let mut plain = Vec::with_capacity(quoted.len());
  while let Some(byte) = bytes.next() {
    if byte != b'\\' {
      plain.push(byte);
      continue;
    }
    plain.extend(bytes.next().map(|letter| match letter {
      b'0'..=b'3' => {
        let digits = iter::once(letter).chain(bytes.by_ref().take(2));
        digits.fold(0, |number, digit| number << 3 | digit & 7)
      }
      b'a' => 7,
      b'b' => 8,
      b't' => b'\t',
      b'n' => b'\n',
      b'v' => 11,
      b'f' => 12,
      b'r' => b'\r',
      other => other,
    }));
  }
  plain
}

/// Only this entry. As a pattern it does not hold for what is in a folder in its place, and a `\` makes it one.
fn exactly(name: &[u8]) -> String {
  let mut pattern = ":/!:".to_owned();
  let mut is_first = true;
  for piece in name.utf8_chunks() {
    for letter in piece.valid().chars() {
      if is_first || matches!(letter, '*' | '?' | '[' | '\\') {
        pattern.push('\\');
      }
      pattern.push(letter);
      is_first = false;
    }
    pattern.extend(iter::repeat_n(NO_ASCII, piece.invalid().len()));
    is_first &= piece.invalid().is_empty();
  }
  pattern
}

/// Those whose pattern could hold for each other have the same.
fn shape(name: &[u8]) -> Vec<u8> {
  let blurred = name.iter().map(|byte| if byte.is_ascii() { *byte } else { 0xff });
  blurred.collect()
}

struct Unknown {
  folder: String,
  leads_away: Option<GitError>,
}

#[derive(Default)]
struct Known {
  files: HashMap<String, Entry>,
  folders: HashSet<String>,
}

struct Walk {
  looked: Looked,
  /// By folder, what the index has in it.
  known: HashMap<String, Known>,
  /// A junction can lead back to where one came from.
  seen: HashSet<PathBuf>,
  index: Index,
}

impl Walk {
  fn among(top: &Path, entries: Vec<Entry>) -> Result<Self, GitError> {
    let mut walk = Self {
      looked: Looked::open(top)?,
      known: HashMap::new(),
      seen: HashSet::new(),
      index: Index::default(),
    };
    let blurred = entries.iter().filter(|entry| str::from_utf8(&entry.name).is_err());
    let blurred: HashSet<_> = blurred.map(|entry| shape(&entry.name)).collect();
    for entry in entries {
      let is_told_apart = blurred.is_empty() || !blurred.contains(&shape(&entry.name));
      match entry.plain_name().filter(|_| is_told_apart).map(str::to_owned) {
        Some(name) => walk.add(&name, entry),
        // Nobody can say how it stands, so it counts as changed.
        None => walk.index.kept.push(entry.kept(entry.is_submodule)),
      }
    }
    Ok(walk)
  }

  fn add(&mut self, name: &str, entry: Entry) {
    let (mut folder, last) = name.rsplit_once('/').unwrap_or(("", name));
    let known = self.known.entry(folder.into()).or_default();
    known.files.insert(last.into(), entry);
    while !folder.is_empty() {
      let (above, last) = folder.rsplit_once('/').unwrap_or(("", folder));
      let known = self.known.entry(above.into()).or_default();
      if !known.folders.insert(last.into()) {
        break;
      }
      folder = above;
    }
  }

  /// Goes through these folders and all below them that the index has. What it does not have comes back.
  fn through(&mut self, folders: Vec<String>) -> Result<Vec<Unknown>, GitError> {
    let mut unknown = Vec::new();
    let mut open = Vec::new();
    for folder in folders {
      let full = self.full(&folder)?;
      let is_known = self.known.contains_key(&folder);
      if self.seen.insert(full.clone()) || is_known {
        open.push((folder, full));
      }
    }
    while let Some((folder, full)) = open.pop() {
      let mut known = self.known.remove(&folder).unwrap_or_default();
      let listed: Vec<_> = match fs::read_dir(&full) {
        Ok(listed) => listed.flatten().collect(),
        Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => continue,
        Err(_) => Vec::new(),
      };
      for entry in listed {
        let (name, kind) = (entry.file_name().to_string_lossy().into_owned(), entry.file_type()?);
        let path = joined(&folder, &name);
        if kind.is_file() {
          let is_looked_away = known.files.remove(&name).is_some_and(|entry| entry.is_looked_away);
          self.index.looked_away.extend(is_looked_away.then_some(path));
        } else if name.eq_ignore_ascii_case(".git") || known.files.get(&name).is_some_and(|entry| entry.is_submodule) {
          // Git looks for nothing new in these.
        } else if kind.is_dir() && known.folders.remove(&name) {
          open.push((path, entry.path()));
        } else if kind.is_dir() || is_junction(&entry.path()) {
          let leads_away = self.leads_away(&path, &entry.path(), kind.is_symlink()).err();
          unknown.push(Unknown {
            folder: path,
            leads_away,
          });
        }
      }
      // What is left is not there, is something else by now, or is found by a short name or in other letters.
      for (name, entry) in known.files {
        self.look_at(&joined(&folder, &name), &full.join(&name), &entry);
      }
      for name in known.folders {
        let (path, there) = (joined(&folder, &name), full.join(&name));
        match there.symlink_metadata() {
          Ok(found) if found.is_dir() => open.push((path, there)),
          Ok(found) if found.is_symlink() => {
            self.follow(&path)?;
            if is_junction(&there) {
              open.push((path.clone(), self.full(&path)?));
            }
          }
          _ => {}
        }
      }
    }
    Ok(unknown)
  }

  fn full(&self, folder: &str) -> Result<PathBuf, GitError> {
    let path = self.looked.top.join(folder);
    self.looked.goes_to(&path, &path)
  }

  /// Git does not look for changes behind a symbolic link, but it reads the attributes that it finds there.
  fn follow(&self, link: &str) -> Result<(), GitError> {
    let below = format!("{link}/");
    let folders = self.known.keys().filter(|folder| folder.starts_with(&below));
    let mut folders = iter::once(link).chain(folders.map(|folder| &**folder));
    folders.try_for_each(|folder| self.full(folder).map(drop))
  }

  fn leads_away(&self, folder: &str, there: &Path, is_link: bool) -> Result<(), GitError> {
    let path = self.looked.top.join(folder);
    if is_link {
      self.looked.goes_to(&path, &path)?;
    }
    match there.join(".git").symlink_metadata() {
      Ok(_) => self.looked.git_of(&path).map(drop),
      Err(_) => Ok(()),
    }
  }

  fn look_at(&mut self, name: &str, there: &Path, entry: &Entry) {
    let Ok(found) = there.symlink_metadata() else { return };
    if entry.is_looked_away {
      self.index.looked_away.push(name.into());
    }
    if !found.is_dir() && !is_junction(there) {
      return;
    }
    let is_kept = self.full(name).map_or(true, |folder| match entry.is_submodule {
      // Git says nothing of what is in it, whether it was fetched or not.
      true => fs::read_dir(folder).map_or(true, |mut inside| inside.next().is_some()),
      false => folder.join(".git").symlink_metadata().is_ok(),
    });
    if is_kept {
      self.index.kept.push(entry.kept(true));
    }
  }
}

fn joined(folder: &str, name: &str) -> String {
  match folder {
    "" => name.into(),
    folder => format!("{folder}/{name}"),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn worktree_index_is_read_byte_by_byte() {
    for (said, name) in [
      ("a b.txt", &b"a b.txt"[..]),
      (r#""caf\351""#, b"caf\xe9"),
      (r#""caf\303\251\t\\\"x\"""#, "café\t\\\"x\"".as_bytes()),
      (r#""\001""#, b"\x01"),
    ] {
      assert_eq!(unquoted(said), name, "{said}");
    }
    let entry = |line: &str| Entry::of(line).map(|entry| (entry.is_submodule, entry.is_looked_away));
    assert_eq!(entry("H 100644 0a1b 0\ta.txt"), Some((false, false)));
    assert_eq!(entry("H 160000 0a1b 0\tvendor/a"), Some((true, false)));
    assert_eq!(entry("h 100644 0a1b 0\ta.txt"), Some((false, true)));
    assert_eq!(entry("S 100644 0a1b 0\ta.txt"), Some((false, true)));
    assert_eq!(entry("something new"), None);
  }

  #[test]
  fn worktree_index_has_names_that_are_none_on_windows() {
    let plain = |name: &[u8]| {
      let entry = Entry {
        name: name.into(),
        is_submodule: false,
        is_looked_away: false,
      };
      entry.plain_name().is_some()
    };
    for name in ["a.txt", ".gitignore", "vendor/a [b]", "ä/é"] {
      assert!(plain(name.as_bytes()), "{name}");
    }
    for name in [
      "//server/share/x",
      r"\\server\share\x",
      "C:/x",
      "../x",
      "a/../../x",
      "a//b",
      "a./b",
      "a /b",
      "",
    ] {
      assert!(!plain(name.as_bytes()), "{name}");
    }
    assert!(!plain(b"caf\xe9/a"));
  }

  #[test]
  fn worktree_entry_is_taken_away_by_a_pattern_of_its_own() {
    assert_eq!(exactly(b"thing"), r":/!:\thing");
    assert_eq!(exactly(b"[a]*\\"), r":/!:\[a]\*\\");
    assert_eq!(exactly("é/a b".as_bytes()), r":/!:\é/a b");
    assert_eq!(exactly(b"caf\xe9/x"), r":/!:\caf[! -~]/x");
    assert_eq!(exactly(b"\xe9\xe8x*"), r":/!:[! -~][! -~]x\*");
  }
}
