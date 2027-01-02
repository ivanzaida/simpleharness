//! Windows sends the sign-in of the person as soon as a path on a share is looked at. So whatever could lead git to one is looked
//! through before git is asked anything.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use tokio::task::spawn_blocking;

use super::git::{Git, GitError};
use crate::instructions::project::{beginning, is_repository};
use crate::tools::path::{Place, Workspace, plain};

/// Git follows them no deeper.
const MOST_ALTERNATES: usize = 6;
const LONGEST_ALTERNATES: usize = 1024 * 1024;
const LONGEST_LINE: usize = 4 * 1024;
/// More than anybody has, and each goes into the environment of git.
const MOST_TAKEN_AWAY: usize = 1000;
const MOST_SETTINGS_FILES: usize = 100;
/// Of all settings of git 2.56 these are the paths that our commands follow, beside each `include`.
const PLACES: [&str; 4] = [
  "core.worktree",
  "core.excludesfile",
  "core.attributesfile",
  "diff.orderfile",
];
/// Git looks whether such a path is there as soon as it reads the setting, also if a later one takes its place.
const OPTIONAL: &str = ":(optional)";
const OF_GIT: &str = "%(prefix)/";

#[derive(Clone, Debug)]
pub struct Repository {
  pub top: PathBuf,
  pub own: PathBuf,
  pub common: PathBuf,
  pub taken_away: Vec<(String, String)>,
  pub filters: Vec<String>,
}

impl Repository {
  pub async fn around(git: &Git, project: &Path) -> Result<Self, GitError> {
    let project = project.to_owned();
    let top = blocking(move || {
      let project = project.canonicalize()?;
      let top = top_around(&project);
      let is_bare = || {
        ["HEAD", "objects", "refs"]
          .iter()
          .all(|part| project.join(part).exists())
      };
      match top {
        Some(top) => Ok(PathBuf::from(plain(top))),
        None if is_bare() => Err(GitError::Bare),
        None => Err(GitError::NoRepository),
      }
    });
    Self::at(git, &top.await?).await
  }

  pub async fn at(git: &Git, top: &Path) -> Result<Self, GitError> {
    let top = top.to_owned();
    let (mut repository, looked) = blocking(move || {
      let looked = Looked::open(&top)?;
      let own = looked.git_of(&top)?.ok_or(GitError::NoRepository)?;
      let common = looked.common_of(&own)?;
      looked.follow_links([&own, &common])?;
      looked.follow_alternates(&common)?;
      looked.follow_other_worktrees(&common)?;
      let repository = Self {
        top,
        own,
        common,
        taken_away: Vec::new(),
        filters: Vec::new(),
      };
      Ok((repository, looked))
    })
    .await?;
    repository.read_settings(git, looked).await?;
    Ok(repository)
  }

  pub fn in_new_worktree(&self, top: &Path, own: &Path) -> Self {
    Self {
      top: top.into(),
      own: own.into(),
      ..self.clone()
    }
  }

  async fn read_settings(&mut self, git: &Git, looked: Looked) -> Result<(), GitError> {
    let mut open: Vec<_> = [&self.common, &self.own]
      .iter()
      .flat_map(|folder| ["config", "config.worktree"].map(|name| folder.join(name)))
      .collect();
    let (mut seen, mut names) = (BTreeSet::new(), BTreeSet::new());
    let mut is_bare = false;
    while let Some(file) = open.pop() {
      if !seen.insert(file.clone()) || !file.is_file() {
        continue;
      }
      if seen.len() > MOST_SETTINGS_FILES {
        return Err(GitError::fault("its settings are in too many files"));
      }
      let folder = file.parent().unwrap_or(&file);
      for (name, value) in git.settings_in(&file).await? {
        let is_on = value.as_ref().is_none_or(|value| is_yes(value));
        let value = value.unwrap_or_default();
        let is_include = (name.starts_with("include.") || name.starts_with("includeif.")) && name.ends_with(".path");
        let is_place = PLACES.contains(&&*name) || value.starts_with(OPTIONAL);
        let begins_at = if name == "core.worktree" { &self.own } else { &self.top };
        // A condition can hold for a worktree that does not hold here, so each counts.
        if is_include && let Some(path) = looked.named(&file, &value, folder)? {
          open.push(path);
        } else if is_place {
          looked.named(&file, &value, begins_at)?;
        } else if name == "extensions.refstorage"
          && let Some((_, payload)) = value.split_once("://")
        {
          looked.goes_to(&file, &self.common.join(payload))?;
        } else if name == "core.bare" && file == self.common.join("config") {
          is_bare = is_on;
        }
        names.insert(name);
      }
    }
    if is_bare && self.own == self.common {
      return Err(GitError::Bare);
    }
    // The next one says nothing if this is no whole repository.
    git.lines(self, &["rev-parse", "--git-dir"]).await?;
    // Also those of the person: theirs need not run without a question either, and some ask a server.
    names.extend(git.lines(self, &["config", "--list", "--name-only"]).await?);
    let (taken_away, filters) = taken_away(&names);
    if taken_away.len() > MOST_TAKEN_AWAY {
      return Err(GitError::fault("its settings name too many programs"));
    }
    (self.taken_away, self.filters) = (taken_away, filters);
    Ok(())
  }
}

pub(super) fn top_around(project: &Path) -> Option<&Path> {
  project.ancestors().find(|folder| is_repository(folder))
}

fn is_yes(value: &str) -> bool {
  ["true", "yes", "on", "1"].contains(&&*value.to_lowercase())
}

fn taken_away(names: &BTreeSet<String>) -> (Vec<(String, String)>, Vec<String>) {
  let of = |section: &str| -> BTreeSet<String> {
    let names = names.iter().filter_map(|name| name.strip_prefix(section));
    names
      .filter_map(|name| Some(name.rsplit_once('.')?.0.to_owned()))
      .collect()
  };
  let filters: Vec<_> = of("filter.").into_iter().collect();
  let mut taken_away = Vec::new();
  for filter in &filters {
    let off = |what: &str, value: &str| (format!("filter.{filter}.{what}"), value.to_owned());
    taken_away.extend(["clean", "smudge", "process"].map(|what| off(what, "")));
    taken_away.push(off("required", "false"));
  }
  taken_away.extend(
    of("hook.")
      .into_iter()
      .map(|hook| (format!("hook.{hook}.enabled"), "false".into())),
  );
  (taken_away, filters)
}

/// For what follows on the folder of git or of the person. An absolute path git would take as it is there, and with `..` one could go
/// from there to a link of the repository.
fn stays_below(path: &str) -> bool {
  let mut names = path.split(['/', '\\']);
  !path.starts_with(['/', '\\']) && names.all(|name| name != ".." && !name.contains(':'))
}

pub(super) struct Looked {
  pub top: PathBuf,
  workspace: Workspace,
}

impl Looked {
  pub fn open(top: &Path) -> Result<Self, GitError> {
    Ok(Self {
      top: top.into(),
      workspace: Workspace::open(top, &[], None)?,
    })
  }

  fn find(&self, path: &Path) -> Result<Place, String> {
    self.workspace.find(&path.to_string_lossy())
  }

  pub fn goes_to(&self, file: &Path, path: &Path) -> Result<PathBuf, GitError> {
    // Git reads the bytes, up to a zero, and could find something by them where nothing is found here.
    let is_told = |path: &Path| !path.to_string_lossy().contains([char::REPLACEMENT_CHARACTER, '\0']);
    let place = Some(path)
      .filter(|path| is_told(path))
      .and_then(|path| self.find(path).ok());
    let place = place.ok_or_else(|| self.leads_away(file))?;
    Ok(plain(&place.full).into())
  }

  /// In a worktree and in a submodule `.git` is a file that names the folder. `None` if there is no `.git`.
  pub fn git_of(&self, folder: &Path) -> Result<Option<PathBuf>, GitError> {
    let git = folder.join(".git");
    match self.line(&git)? {
      Some(line) => {
        let named = line.strip_prefix("gitdir:").map(|named| folder.join(named.trim()));
        named.map(|named| self.goes_to(&git, &named)).transpose()
      }
      None => {
        let there = self.goes_to(&git, &git)?;
        Ok(there.exists().then_some(there))
      }
    }
  }

  pub fn common_of(&self, own: &Path) -> Result<PathBuf, GitError> {
    let file = own.join("commondir");
    match self.line(&file)? {
      Some(line) => self.goes_to(&file, &own.join(line)),
      None => Ok(own.into()),
    }
  }

  /// `None` if there is no such file. One that cannot be read here can lead git anywhere.
  pub fn line(&self, file: &Path) -> Result<Option<String>, GitError> {
    let place = self.find(file).map_err(|_| self.leads_away(file))?;
    match beginning(&place, LONGEST_LINE) {
      Ok((text, 0)) => Ok(Some(text.lines().next().unwrap_or_default().trim().to_owned())),
      Err(_) if !place.full.is_file() => Ok(None),
      _ => Err(self.leads_away(file)),
    }
  }

  /// `None` if there is no such file, or if it is not read whole.
  pub fn text(&self, file: &Path, most: usize) -> Option<String> {
    match beginning(&self.find(file).ok()?, most) {
      Ok((text, 0)) => Some(text),
      _ => None,
    }
  }

  fn leads_away(&self, file: &Path) -> GitError {
    GitError::OnTheNetwork {
      file: file.strip_prefix(&self.top).unwrap_or(file).display().to_string(),
    }
  }

  /// `None` for what is empty or in the folder of git itself.
  fn named(&self, file: &Path, value: &str, begins_at: &Path) -> Result<Option<PathBuf>, GitError> {
    let value = value.strip_prefix(OPTIONAL).unwrap_or(value);
    let path = match (value.strip_prefix(OF_GIT), value.strip_prefix("~/")) {
      (Some(path), _) if stays_below(path) => return Ok(None),
      (_, Some(path)) if stays_below(path) => std::env::home_dir().map(|home| home.join(path)),
      (Some(_), _) | (_, Some(_)) => None,
      _ if value.is_empty() => return Ok(None),
      // Git takes one without a drive from the drive that it works on.
      _ if value.starts_with(['/', '\\']) => Some(self.top.join(value)),
      _ => Some(begins_at.join(value)),
    };
    let path = path.ok_or_else(|| self.leads_away(file))?;
    self.goes_to(file, &path).map(Some)
  }

  fn follow_links(&self, folders: [&PathBuf; 2]) -> Result<(), GitError> {
    let [own, common] = folders;
    let mut open: Vec<_> = folders.map(Clone::clone).into();
    // Git does not look into these for us. The first two can be large.
    let left_out = ["modules", "lfs", "hooks"].map(|name| [own.join(name), common.join(name)]);
    let mut seen = BTreeSet::from_iter(left_out.into_iter().flatten());
    while let Some(folder) = open.pop() {
      if !seen.insert(folder.clone()) {
        continue;
      }
      let Ok(entries) = fs::read_dir(&folder) else { continue };
      for entry in entries {
        let entry = entry?;
        let (path, kind) = (entry.path(), entry.file_type()?);
        if kind.is_symlink() {
          let path = self.goes_to(&path, &path)?;
          open.extend(path.is_dir().then_some(path));
        } else if kind.is_dir() {
          open.push(path);
        }
      }
    }
    Ok(())
  }

  fn follow_alternates(&self, common: &Path) -> Result<(), GitError> {
    let mut objects = vec![common.join("objects")];
    for _ in 0..MOST_ALTERNATES {
      let mut next = Vec::new();
      for objects in objects {
        let file = objects.join("info").join("alternates");
        let Ok(place) = self.find(&file) else {
          self.goes_to(&file, &file)?;
          continue;
        };
        let Ok((text, missing)) = beginning(&place, LONGEST_ALTERNATES) else {
          if place.full.exists() {
            return Err(GitError::fault(format!("`{}` cannot be read", file.display())));
          }
          continue;
        };
        for line in text.lines().filter(|line| !line.is_empty() && !line.starts_with('#')) {
          // Git takes one in quotes apart by rules of its own.
          if missing > 0 || line.starts_with('"') {
            return Err(GitError::fault(format!("`{}` cannot be followed", file.display())));
          }
          next.push(self.goes_to(&file, &objects.join(line))?);
        }
      }
      objects = next;
    }
    Ok(())
  }

  /// Git looks whether each of them is there.
  fn follow_other_worktrees(&self, common: &Path) -> Result<(), GitError> {
    let Ok(all) = fs::read_dir(common.join("worktrees")) else {
      return Ok(());
    };
    for own in all {
      let own = own?.path();
      let file = own.join("gitdir");
      if let Some(line) = self.line(&file)? {
        self.goes_to(&file, &own.join(line))?;
      }
    }
    Ok(())
  }
}

pub(super) async fn blocking<T: Send + 'static>(
  work: impl FnOnce() -> Result<T, GitError> + Send + 'static,
) -> Result<T, GitError> {
  let done = spawn_blocking(work).await;
  done.unwrap_or_else(|error| {
    tracing::error!(%error, "a worktree could not be looked at");
    Err(GitError::fault("a fault in simpleharness"))
  })
}
