//! What git leaves out of the folders that a walk comes through.
//!
//! The crate that walks can tell that by itself. But it opens whatever a file `.git` names and follows every link, to a
//! network share as well, and a project can come from anybody. So it reads none of git's files, and those that are read
//! here are looked up by [`Workspace`], like a path that a model wrote.

mod rule;

use std::collections::HashMap;
use std::ffi::OsStr;
use std::io::{self, Read};
use std::iter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError, RwLock};

use tokio_util::sync::CancellationToken;

use rule::{Rule, Way};

use super::answer::Few;
use crate::instructions::project::{git_folder, git_line, is_repository};
use crate::tools::path::{Place, Workspace, open, plain};

/// Of a file with rules, in bytes without the ends of its lines, and in lines. The longest one that we know of in a real
/// project has 126 KB and 2,405 lines (Joplin, December 2026: each file that its build makes). In a debug build a walk past
/// 34,000 files and folders takes 0.2 s longer with it. Each of them is compared with every line, so without an end some
/// files would take minutes.
const MOST_OF_A_FILE: usize = 160 * 1024;
const MOST_LINES: usize = 5000;
/// Of all files with rules in one walk, in bytes, for a project can have such a file in every folder. When there is no room
/// for all of a file, none of it counts. A whole walk took 6 MB for eight files of 128 KB like Joplin's, and 100 MB for the
/// costliest that can count, a million lines with one `?` each.
///
/// The slowest that can count are lines such as `*b*`. A megabyte of them, in 70 folders one inside the other, keeps one
/// processor busy for 12 ms with each file that has a usual name, and for 0.12 s with one whose name has 255 letters. In a
/// debug build it is 0.5 s and 6 s. Nobody needs to wait for that: a stop reaches every comparison, see [`Way`].
const MOST_IN_ALL: usize = 1024 * 1024;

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

/// What counts in one folder, besides what counts in the one above it.
#[derive(Default)]
struct Rules {
  above: Option<Arc<Rules>>,
  gitignore: Vec<Rule>,
  exclude: Vec<Rule>,
  /// How many names lead to this folder. What the rules are about begins behind them.
  names: usize,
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
  /// not to be asked about. Once it is stopped, the answer comes soon and no longer counts.
  pub fn has(&self, path: &Path, is_folder: bool, stop: &CancellationToken) -> bool {
    let Some(folder) = path.parent() else { return false };
    let rules = self.rules(folder);
    let names: Vec<_> = path.iter().map(OsStr::as_encoded_bytes).collect();
    let last = |of: fn(&Rules) -> &[Rule]| {
      // The rules further down count more, and in one file the last one does.
      let mut folders = iter::successors(Some(&*rules), |rules| rules.above.as_deref());
      folders.find_map(|rules| {
        let (below, rules) = (names.get(rules.names..)?, of(rules));
        let way = (!rules.is_empty()).then(|| Way::new(below, is_folder, stop))?;
        rules.iter().rfind(|rule| rule.means(&way))
      })
    };
    // Every `.gitignore` counts more than any `.git/info/exclude`, wherever they are.
    let said = last(|rules| &rules.gitignore).or_else(|| last(|rules| &rules.exclude));
    said.is_some_and(|rule| rule.ignores)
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
    let [exclude, gitignore] = [exclude, gitignore].map(|file| file.map_or_else(Vec::new, |file| self.read(&file)));
    // A repository inside another one is left to itself.
    let begins_anew = is_repository && self.in_git;
    if exclude.is_empty() && gitignore.is_empty() && !begins_anew {
      return above;
    }
    Arc::new(Rules {
      above: (!begins_anew).then_some(above),
      gitignore,
      exclude,
      names: folder.iter().count(),
    })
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

  /// The rules in a file. One that cannot be read has none, as for git.
  fn read(&self, file: &Place) -> Vec<Rule> {
    let mut text = Vec::new();
    // One byte more than can count, with the ends of the lines, tells whether there is more.
    let most = MOST_OF_A_FILE + MOST_LINES * b"\r\n".len() + 1;
    let read = open(file).and_then(|file| file.take(most as u64).read_to_end(&mut text));
    if read.is_err() {
      return Vec::new();
    }
    let (mut lines, mut is_cut) = lines_that_count(&text);
    let bytes = lines.iter().map(|line| line.len()).sum();
    let room = |room: usize| room.checked_sub(bytes);
    if self
      .room
      .fetch_update(Ordering::Relaxed, Ordering::Relaxed, room)
      .is_err()
    {
      is_cut = true;
      lines.clear();
    }
    if is_cut {
      let path = match self.is_in_project {
        true => file.shown.clone(),
        false => plain(&file.full),
      };
      let mut cut = self.cut.lock().unwrap_or_else(PoisonError::into_inner);
      cut.add(format!("`{path}`"));
    }
    if let Some(first) = lines.first_mut() {
      // The mark of UTF-8.
      *first = first.strip_prefix(b"\xef\xbb\xbf").unwrap_or(first);
    }
    lines.into_iter().filter_map(Rule::new).collect()
  }
}

/// Follows no link.
fn is_there(path: &Path) -> bool {
  path.symlink_metadata().is_ok()
}

/// The lines at the beginning of a file that count, each without its end, and whether there is more. How lines end does not
/// matter: Git for Windows makes `\r\n` of `\n` when it writes a project to the disk.
fn lines_that_count(text: &[u8]) -> (Vec<&[u8]>, bool) {
  let lines = text.split_inclusive(|byte| *byte == b'\n').map(|line| {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    line.strip_suffix(b"\r").unwrap_or(line)
  });
  let (mut lines, mut counted, mut room) = (lines.peekable(), Vec::new(), MOST_OF_A_FILE);
  while counted.len() < MOST_LINES
    && let Some(line) = lines.next_if(|line| line.len() <= room)
  {
    room -= line.len();
    counted.push(line);
  }
  (counted, lines.peek().is_some())
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::tools::path::MOST_LEVELS;

  /// They let go of each other one inside the other, and a thread whose stack is full ends the whole runner.
  #[test]
  fn list_files_can_have_rules_on_every_level() {
    let mut rules = Arc::<Rules>::default();
    for names in 1..=4 * MOST_LEVELS {
      rules = Arc::new(Rules {
        above: Some(rules),
        names,
        ..Rules::default()
      });
    }
    // As large as those of the threads that walk.
    let thread = std::thread::Builder::new().stack_size(2 << 20);
    thread.spawn(move || drop(rules)).unwrap().join().unwrap();
  }
}
