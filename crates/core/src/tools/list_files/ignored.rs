//! What git leaves out of the folders that a walk comes through.
//!
//! The crate that walks can tell that by itself. But it opens whatever a file `.git` names and follows every link, to a
//! network share as well, and a project can come from anybody. So it reads none of git's files, and those that are read
//! here are looked up by [`Workspace`], like a path that a model wrote.

use std::collections::HashMap;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError, RwLock};

use ignore::gitignore::{Gitignore, GitignoreBuilder};

use super::answer::Few;
use crate::instructions::project::{git_folder, git_line, is_repository};
use crate::tools::path::{Place, Workspace, open, plain};

/// Of a file with rules, in bytes and in lines. The longest one that we know of in a real project has 126 KB and 2,405 lines
/// (Joplin, December 2026: each file that its build makes). In a debug build as much as this takes 0.4 s and 50 MB, and the
/// costliest rules that we found 0.6 s and 120 MB.
const MOST_OF_A_FILE: usize = 128 * 1024;
const MOST_LINES: usize = 5000;
/// Of all files with rules in one walk, in bytes, for a project can have such a file in every folder. When there is no room
/// for all of a file, none of it counts.
const MOST_IN_ALL: usize = 1024 * 1024;
/// Lines that become one matcher. It can have 10 MB, and one that needs more is not made at all: 160 KB of names are too
/// much.
const LINES_AT_ONCE: usize = 1000;

pub struct Ignored {
  /// Knows which files may be looked at.
  workspace: Workspace,
  /// The same with the trusted folders. They only matter on a network share, and that may be slow or gone, so nobody looks
  /// at them before something leads to a share.
  trusting: LazyLock<Option<Workspace>, Box<dyn FnOnce() -> Option<Workspace> + Send>>,
  /// No `.gitignore` above this folder counts: it is the root of the repository, or without one what the tool said.
  top: PathBuf,
  in_git: bool,
  /// The rules in each folder that was asked about. A walk asks about a folder before it goes further down.
  known: RwLock<HashMap<PathBuf, Arc<Rules>>>,
  /// How many bytes of rules can still count.
  room: AtomicUsize,
  /// Files of which not all rules count.
  cut: Mutex<Few>,
  /// Whether paths are shown from the project's folder on. Otherwise they are whole.
  is_in_project: bool,
}

/// What counts in one folder. The rules of a folder further down come later and count more.
#[derive(Clone, Default)]
struct Rules {
  /// Of each `.git/info/exclude`. The others count more, wherever they are.
  excludes: Vec<Arc<Gitignore>>,
  /// Of each `.gitignore`.
  gitignores: Vec<Arc<Gitignore>>,
}

impl Ignored {
  /// For a walk that starts in this folder. Without a repository around it, what is above `top` does not count: one in the
  /// person's own folder, where some keep their settings in git, would hide the whole project. `top` is as the disk spells
  /// it.
  pub fn from(start: &Place, top: &Path, trusted: &[PathBuf]) -> io::Result<Self> {
    let repository = start.full.ancestors().find(|folder| is_repository(folder));
    let repository = repository.map(Path::to_owned);
    // On a network share only what is in one of these may be looked at. On this computer it makes no difference.
    let trusting = {
      let (top, trusted) = (top.to_owned(), [repository.as_slice(), trusted].concat());
      move || Workspace::open(&top, &trusted, None).ok()
    };
    Ok(Self {
      workspace: Workspace::open(top, repository.as_slice(), None)?,
      trusting: LazyLock::new(Box::new(trusting)),
      in_git: repository.is_some(),
      top: repository.unwrap_or_else(|| top.into()),
      known: RwLock::default(),
      room: MOST_IN_ALL.into(),
      cut: Mutex::default(),
      is_in_project: !Path::new(&start.shown).is_absolute(),
    })
  }

  /// For the model, once the walk is over: which files have more rules than count. Empty if there are none.
  pub fn note(&self) -> String {
    let cut = self.cut.lock().unwrap_or_else(PoisonError::into_inner);
    cut.note(
      "There are too many rules in these files, so not all of them count, and some of what git ignores is not left out",
    )
  }

  /// Whether git leaves this out, a file or a folder somewhere below the start. What is in a folder that is left out is
  /// not to be asked about.
  pub fn has(&self, path: &Path, is_folder: bool) -> bool {
    let Some(folder) = path.parent() else { return false };
    let rules = self.rules(folder);
    let mut said = rules.excludes.iter().chain(&rules.gitignores).rev();
    let said = said.find_map(|rules| Some(rules.matched(path, is_folder)).filter(|said| !said.is_none()));
    said.is_some_and(|said| said.is_ignore())
  }

  fn rules(&self, folder: &Path) -> Arc<Rules> {
    if let Some(rules) = self.known.read().unwrap_or_else(PoisonError::into_inner).get(folder) {
      return rules.clone();
    }
    let above = match folder.parent() {
      Some(parent) if folder != self.top => self.rules(parent),
      _ => Arc::default(),
    };
    let rules = self.with_its_own(folder, above);
    let mut known = self.known.write().unwrap_or_else(PoisonError::into_inner);
    known.insert(folder.into(), rules.clone());
    rules
  }

  /// The rules in a folder, given those in the one above it.
  fn with_its_own(&self, folder: &Path, above: Arc<Rules>) -> Arc<Rules> {
    let is_repository = is_repository(folder);
    let exclude = is_repository.then(|| self.exclude(folder)).flatten();
    let gitignore = folder.join(".gitignore");
    let gitignore = is_there(&gitignore).then(|| self.find(&gitignore)).flatten();
    let [exclude, gitignore] =
      [exclude, gitignore].map(|file| file.map_or_else(Vec::new, |file| self.read(folder, &file)));
    // A repository inside another one is left to itself.
    let begins_anew = is_repository && self.in_git;
    if exclude.is_empty() && gitignore.is_empty() && !begins_anew {
      return above;
    }
    let mut rules = match begins_anew {
      true => Rules::default(),
      false => Arc::unwrap_or_clone(above),
    };
    rules.excludes.extend(exclude);
    rules.gitignores.extend(gitignore);
    Arc::new(rules)
  }

  /// The file with the rules that the repository with this root keeps to itself, as Git 2.56 finds it. The folder of a
  /// worktree names in `commondir` that of the repository.
  fn exclude(&self, root: &Path) -> Option<Place> {
    let git = self.find(&git_folder(root, |path| self.find(path))?)?.full;
    let common = self.find(&git.join("commondir")).and_then(|file| git_line(&file));
    self.find(&git.join(common.unwrap_or_default()).join("info/exclude"))
  }

  /// `None` also for what is not to be looked at.
  fn find(&self, path: &Path) -> Option<Place> {
    let path = path.to_string_lossy();
    let found = self.workspace.find(&path);
    found.or_else(|why| self.trusting.as_ref().ok_or(why)?.find(&path)).ok()
  }

  /// The rules in a file, for what is in this folder. As in git, a line that is wrong does not count, and neither does a file
  /// that cannot be read.
  fn read(&self, folder: &Path, file: &Place) -> Vec<Arc<Gitignore>> {
    let mut text = Vec::new();
    // One byte more than counts tells whether there is more.
    let read = open(file).and_then(|file| file.take(MOST_OF_A_FILE as u64 + 1).read_to_end(&mut text));
    if read.is_err() {
      return Vec::new();
    }
    let mut lines = lines_that_count(&text);
    let bytes = lines.iter().map(|line| line.len()).sum();
    let mut is_cut = bytes < text.len();
    if let Some(first) = lines.first_mut() {
      // The mark of UTF-8.
      *first = first.strip_prefix(b"\xef\xbb\xbf").unwrap_or(first);
    }
    let room = |room: usize| room.checked_sub(bytes);
    if self
      .room
      .fetch_update(Ordering::Relaxed, Ordering::Relaxed, room)
      .is_err()
    {
      is_cut = true;
      lines.clear();
    }
    let mut all = Vec::new();
    for lines in lines.chunks(LINES_AT_ONCE) {
      match rules(folder, lines) {
        Ok(rules) if rules.is_empty() => {}
        Ok(rules) => all.push(Arc::new(rules)),
        Err(_) => is_cut = true,
      }
    }
    if is_cut {
      let path = match self.is_in_project {
        true => file.shown.clone(),
        false => plain(&file.full),
      };
      let mut cut = self.cut.lock().unwrap_or_else(PoisonError::into_inner);
      cut.add(format!("`{path}`"));
    }
    all
  }
}

/// Follows no link.
fn is_there(path: &Path) -> bool {
  path.symlink_metadata().is_ok()
}

/// The whole lines at the beginning of a file, each with its end. The text may end one byte after the most that counts.
fn lines_that_count(text: &[u8]) -> Vec<&[u8]> {
  let mut bytes = 0;
  let lines = text.split_inclusive(|byte| *byte == b'\n').take(MOST_LINES);
  let fits = |line: &&[u8]| {
    bytes += line.len();
    bytes <= MOST_OF_A_FILE
  };
  lines.take_while(fits).collect()
}

/// The error is about all of them together.
fn rules(folder: &Path, lines: &[&[u8]]) -> Result<Gitignore, ignore::Error> {
  let mut rules = GitignoreBuilder::new(folder);
  // Git for Windows does not look at the letter case either.
  rules.case_insensitive(true)?;
  for line in lines.iter().filter_map(|line| str::from_utf8(line).ok()) {
    // What it returns is what is wrong with the line.
    let _ = rules.add_line(None, line.trim_end_matches(['\r', '\n']));
  }
  rules.build()
}
