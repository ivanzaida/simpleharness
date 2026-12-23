//! What git leaves out of the folders that a walk comes through.
//!
//! The crate that walks can tell that by itself. But it opens whatever a file `.git` names and follows every link, to a
//! network share as well, and a project can come from anybody. So it reads none of git's files, and those that are read
//! here are looked up by [`Workspace`], like a path that a model wrote.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};

use ignore::gitignore::{Gitignore, GitignoreBuilder};

use crate::instructions::project::beginning;
use crate::tools::path::{Place, Workspace};

/// Of a file of git's that holds one line, in bytes.
const MOST_OF_A_LINE: usize = 4 * 1024;

pub struct Ignored {
  /// Knows which files may be looked at.
  workspace: Workspace,
  /// No `.gitignore` above this folder counts: it is the root of the repository, or without one what the tool said.
  top: PathBuf,
  in_git: bool,
  /// The rules in each folder that was asked about. A walk asks about a folder before it goes further down.
  known: RwLock<HashMap<PathBuf, Arc<Rules>>>,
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
  /// person's own folder, where some keep their settings in git, would hide the whole project. All paths are as the disk
  /// spells them.
  pub fn from(start: &Path, top: &Path) -> io::Result<Self> {
    let is_root = |folder: &&Path| is_there(&folder.join(".git"));
    let repository = start.ancestors().find(is_root).map(Path::to_owned);
    Ok(Self {
      // On a network share only what is in one of the two may be looked at. On this computer it makes no difference.
      workspace: Workspace::open(top, repository.as_slice(), None)?,
      in_git: repository.is_some(),
      top: repository.unwrap_or_else(|| top.into()),
      known: RwLock::default(),
    })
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
    let is_repository = is_there(&folder.join(".git"));
    let exclude = is_repository.then(|| self.exclude(folder)).flatten();
    let gitignore = folder.join(".gitignore");
    let gitignore = is_there(&gitignore).then(|| self.find(&gitignore)).flatten();
    let [exclude, gitignore] = [exclude, gitignore].map(|file| read(folder, &file?).map(Arc::new));
    // A repository inside another one is left to itself.
    let begins_anew = is_repository && self.in_git;
    if exclude.is_none() && gitignore.is_none() && !begins_anew {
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

  /// The file with the rules that the repository with this root keeps to itself, as Git 2.56 finds it. In a worktree and in
  /// a submodule `.git` is a file that names the folder, and the one of a worktree names in `commondir` that of the
  /// repository.
  fn exclude(&self, root: &Path) -> Option<Place> {
    let line = |file: &Path| {
      let (text, _) = beginning(&self.find(file)?, MOST_OF_A_LINE).ok()?;
      Some(text.lines().next()?.trim().to_owned())
    };
    let mut git = root.join(".git");
    if let Some(named) = line(&git) {
      git = root.join(named.strip_prefix("gitdir:")?.trim());
    }
    let git = self.find(&git)?.full;
    let common = line(&git.join("commondir")).unwrap_or_default();
    self.find(&git.join(common).join("info/exclude"))
  }

  /// `None` also for what is not to be looked at.
  fn find(&self, path: &Path) -> Option<Place> {
    self.workspace.find(&path.to_string_lossy()).ok()
  }
}

/// Follows no link.
fn is_there(path: &Path) -> bool {
  path.symlink_metadata().is_ok()
}

/// The rules in a file, for what is in this folder. As in git, a line that is wrong does not count, and neither does a file
/// that cannot be read.
fn read(folder: &Path, file: &Place) -> Option<Gitignore> {
  let mut rules = GitignoreBuilder::new(folder);
  // Git for Windows does not look at the letter case either.
  rules.case_insensitive(true).ok()?;
  // What it returns are the lines that are wrong.
  let _ = rules.add(&file.full);
  rules.build().ok().filter(|rules| !rules.is_empty())
}
