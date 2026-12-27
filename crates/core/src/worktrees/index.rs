//! Git asks each folder with a `.git` in it what it is at, and so goes wherever that leads.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::iter;
use std::mem;
use std::path::{Path, PathBuf};
use std::str;

use super::git::{Git, GitError};
use super::repository::{Looked, Repository, blocking};
use crate::tools::path::{is_device, is_junction, shortened};

const LISTED: [&str; 3] = ["ls-files", "-v", "--stage"];
/// Windows finds the folder by its short name as well, and git takes it for this name everywhere.
const SHORT_NAME_OF_GIT: &str = "git~1";
const NOT_IN_A_NAME_ON_WINDOWS: &str = r#"\:*?"<>|"#;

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

impl Kept {
  fn of(folder: &str, is_changed: bool) -> Self {
    Self {
      name: format!("{folder}/"),
      pathspec: format!(":(top,exclude,literal){folder}"),
      is_changed,
    }
  }
}

impl Index {
  /// Of all if `only` is empty.
  pub async fn read(git: &Git, repository: &Repository, only: &str) -> Result<Self, GitError> {
    let entries = listed(git, repository, &LISTED).await?;
    let (top, only) = (repository.top.clone(), only.to_owned());
    let begin = blocking(move || {
      let mut walk = Walk {
        looked: Looked::open(&top)?,
        known: HashMap::new(),
        open: vec![only],
        unknown: Vec::new(),
        seen: HashSet::new(),
        index: Self::default(),
      };
      entries.into_iter().for_each(|(name, entry)| walk.add(&name, entry));
      Ok(walk)
    });
    let mut walk = begin.await?;
    while !walk.open.is_empty() {
      walk = blocking(move || walk.go_on()).await?;
      let ignored = ignored(git, repository, &walk.unknown).await?;
      for Unknown { folder, holds } in mem::take(&mut walk.unknown) {
        match (holds, ignored.contains(&folder)) {
          // Git looks into an ignored one, whatever it was told to leave out.
          (Err(leads_away), true) => return Err(leads_away),
          (Err(_), false) => walk.index.kept.push(Kept::of(&folder, true)),
          (Ok(Holds::More), false) => walk.open.push(folder),
          _ => {}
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

pub async fn has_possible_names(git: &Git, repository: &Repository) -> Result<(), GitError> {
  listed(git, repository, &LISTED).await.map(drop)
}

/// A new worktree gets all of them into its index.
pub async fn commit_has_possible_names(git: &Git, repository: &Repository, commit: &str) -> Result<(), GitError> {
  listed(git, repository, &["ls-tree", "-r", commit]).await.map(drop)
}

/// Git goes to no file for this. For whatever else it does with the index it takes a name as it is, and so could look on a share
/// or pass over another file.
async fn listed(git: &Git, repository: &Repository, arguments: &[&str]) -> Result<Vec<(String, Entry)>, GitError> {
  let arguments = [&["-c", "core.quotePath=true"], arguments].concat();
  let (mut entries, mut impossible) = (Vec::new(), None);
  // The system is asked about each part, and the folders come again and again.
  let mut possible = HashSet::new();
  let mut is_possible = |part: &str| possible.contains(part) || is_a_name(part) && possible.insert(part.to_owned());
  let add = |line: &str| {
    let Some((about, name)) = line.split_once('\t') else {
      return;
    };
    let name = unquoted(name);
    match str::from_utf8(&name) {
      Ok(name) if name.split('/').all(&mut is_possible) => entries.push((name.to_owned(), Entry::of(about))),
      _ => _ = impossible.get_or_insert_with(|| shortened(&String::from_utf8_lossy(&name))),
    }
  };
  git.each(repository, &arguments, "", add).await?;
  impossible.map_or(Ok(entries), |name| Err(GitError::ImpossibleName { name }))
}

fn is_a_name(part: &str) -> bool {
  let is_one = !matches!(part, "" | "." | "..") && !part.contains(|letter| letter < ' ');
  is_one && !is_git(part) && (!cfg!(windows) || is_possible_on_windows(part))
}

/// A Mac that has an older kind of disk passes over these letters, as git knows with `core.protectHFS`.
fn is_git(part: &str) -> bool {
  let passed_over = |letter: &char| matches!(letter, '\u{200C}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{206A}'..='\u{206F}' | '\u{FEFF}');
  let name = part
    .chars()
    .filter(|letter| !passed_over(letter))
    .map(|letter| letter.to_ascii_lowercase());
  name.eq(".git".chars()) || part.eq_ignore_ascii_case(SHORT_NAME_OF_GIT)
}

fn is_possible_on_windows(part: &str) -> bool {
  let stem = part.split('.').next().unwrap_or(part);
  !part.ends_with(['.', ' ']) && !part.contains(|letter| NOT_IN_A_NAME_ON_WINDOWS.contains(letter)) && !is_device(stem)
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
  is_submodule: bool,
  is_looked_away: bool,
}

impl Entry {
  fn of(about: &str) -> Self {
    let (tag, mode) = about.split_once(' ').unwrap_or((about, ""));
    let is_submodule = mode.starts_with("160000");
    let is_told_so = tag == "S" || tag.starts_with(|letter: char| letter.is_ascii_lowercase());
    Self {
      is_submodule,
      is_looked_away: is_told_so && !is_submodule,
    }
  }
}

/// Git puts a name in quotes that has some in it, or a sign that cannot be seen. With `core.quotePath` each byte that is not
/// of ASCII is three digits, and so all of them can be told.
pub(super) fn unquoted(name: &str) -> Vec<u8> {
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
    let Some(letter) = bytes.next() else { break };
    // `\a` is 7, `\b` is 8, and so on.
    let named = (7..).zip(b"abtnvfr").find(|(_, known)| **known == letter);
    plain.push(match (letter, named) {
      (b'0'..=b'3', _) => {
        let digits = iter::once(letter).chain(bytes.by_ref().take(2));
        digits.fold(0, |number, digit| number << 3 | digit & 7)
      }
      (_, Some((byte, _))) => byte,
      _ => letter,
    });
  }
  plain
}

struct Unknown {
  folder: String,
  /// The error if it leads away.
  holds: Result<Holds, GitError>,
}

enum Holds {
  ARepository,
  More,
}

#[derive(Default)]
struct Known {
  files: HashMap<String, Entry>,
  folders: HashSet<String>,
}

struct Walk {
  looked: Looked,
  known: HashMap<String, Known>,
  open: Vec<String>,
  unknown: Vec<Unknown>,
  /// A junction can lead back to where one came from.
  seen: HashSet<PathBuf>,
  index: Index,
}

impl Walk {
  fn add(&mut self, name: &str, entry: Entry) {
    let (mut folder, last) = name.rsplit_once('/').unwrap_or(("", name));
    let known = self.known.entry(folder.into()).or_default();
    // While two versions are merged it has more than one of this name.
    known.files.entry(last.into()).or_insert(entry);
    while !folder.is_empty() {
      let (above, last) = folder.rsplit_once('/').unwrap_or(("", folder));
      let known = self.known.entry(above.into()).or_default();
      if !known.folders.insert(last.into()) {
        break;
      }
      folder = above;
    }
  }

  fn go_on(mut self) -> Result<Self, GitError> {
    let mut open = Vec::new();
    for folder in mem::take(&mut self.open) {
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
          let holds = self.holds(&path, &entry.path(), kind.is_symlink());
          self.unknown.push(Unknown { folder: path, holds });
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
    Ok(self)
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

  fn holds(&self, folder: &str, there: &Path, is_link: bool) -> Result<Holds, GitError> {
    let path = self.looked.top.join(folder);
    if is_link {
      self.looked.goes_to(&path, &path)?;
    }
    if there.join(".git").symlink_metadata().is_err() {
      return Ok(Holds::More);
    }
    let head = self.looked.git_of(&path)?.map(|git| git.join("HEAD"));
    let head = head.filter(|head| head.symlink_metadata().is_ok_and(|head| head.is_file()));
    let head = head.and_then(|head| self.looked.line(&head).ok()?);
    // Where git is not sure to find one it goes on, and so does this.
    Ok(match head.is_some_and(|head| head.starts_with("ref: refs/")) {
      true => Holds::ARepository,
      false => Holds::More,
    })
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
      self.index.kept.push(Kept::of(name, !entry.is_submodule));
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
      (r#""\001\a\r""#, b"\x01\x07\r"),
    ] {
      assert_eq!(unquoted(said), name, "{said}");
    }
    let entry = |about: &str| {
      let entry = Entry::of(about);
      (entry.is_submodule, entry.is_looked_away)
    };
    assert_eq!(entry("H 100644 0a1b 0"), (false, false));
    assert_eq!(entry("H 160000 0a1b 0"), (true, false));
    assert_eq!(entry("h 100644 0a1b 0"), (false, true));
    assert_eq!(entry("S 100644 0a1b 0"), (false, true));
  }
}
