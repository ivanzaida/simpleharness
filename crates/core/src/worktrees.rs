//! A worktree is a folder of git with a branch of its own, in `.simpleharness/worktrees` of the project. What is made or
//! removed goes through a few steps, and the row in the database says beforehand which one is next. So the next runner can
//! finish what a crash has cut off.

use std::collections::HashMap;
use std::fs;
use std::hash::Hash;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use rusqlite::Transaction;
use simpleharness_link::chat::ChatId;
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::worktree::{Beginning, Contents, Obstacle, Stand, WorktreeId, Worktrees as Possible};
use tokio::sync::OwnedMutexGuard;
use tokio_util::sync::CancellationToken;

use crate::instructions::project::{git_folder, git_line};
use crate::keys::unique;
use crate::store::{Store, StoreError};
use crate::tools::path::{Workspace, plain};
pub use folder::is_place;
use git::{Git, GitError};
use look::Status;
use name::{Taken, numbered};
use repository::{Repository, blocking};
use table::{Row, Stage};

mod folder;
pub mod git;
mod look;
mod name;
mod repository;
pub mod table;

const MARK: &str = "simpleharness";

#[derive(Debug, thiserror::Error)]
pub enum WorktreeError {
  #[error("{}", self.told())]
  Gone,
  #[error("{}", self.told())]
  NotThere { folder: String },
  #[error("{}", self.told())]
  NoCommit,
  #[error("{}", self.told())]
  NoSuchCommit { from: String },
  #[error("{}", self.told())]
  BranchGone { branch: String },
  #[error("{}", self.told())]
  Forgotten { folder: String },
  #[error("{}", self.told())]
  InUse { folder: String, why: String },
  #[error("{}", self.told())]
  ChangedSince,
  #[error("{}", self.told())]
  HoldsAnother { folder: String },
  #[error(transparent)]
  Git(#[from] GitError),
  #[error(transparent)]
  Store(#[from] StoreError),
}

impl WorktreeError {
  pub fn told(&self) -> Told {
    match self {
      Self::Gone => told!("worktree.gone"),
      Self::NotThere { folder } => told!("worktree.folder_gone", folder),
      Self::NoCommit => told!("worktree.no_commit"),
      Self::NoSuchCommit { from } => told!("worktree.no_such_commit", commit = from),
      Self::BranchGone { branch } => told!("worktree.branch_gone", branch),
      Self::Forgotten { folder } => told!("worktree.forgotten", folder),
      Self::InUse { folder, why } => told!("worktree.in_use", folder, why),
      Self::ChangedSince => told!("worktree.changed_since"),
      Self::HoldsAnother { folder } => told!("worktree.holds_another", folder),
      Self::Git(error) => error.told(),
      Self::Store(error) => error.told(),
    }
  }
}

type Doors<By> = HashMap<By, Arc<tokio::sync::Mutex<()>>>;

type Listener = Box<dyn Fn(ChatId) + Send + Sync>;

pub struct Worktrees {
  git: Git,
  store: Arc<Store>,
  listener: OnceLock<Listener>,
  /// For each repository, held while a name is taken or given back. What takes long in a new worktree goes on without it.
  doors: Mutex<Doors<PathBuf>>,
  /// Taken before the others, so that nobody makes one that somebody else removes at this moment.
  alone: Mutex<Doors<WorktreeId>>,
}

/// Which commit, and what the branch was called there.
struct Start {
  commit: String,
  branch: Option<String>,
}

impl Worktrees {
  /// `program` is `None` for the git in the PATH.
  pub fn new(store: Arc<Store>, data: PathBuf, program: Option<PathBuf>) -> Self {
    Self {
      git: Git::new(program, data),
      store,
      listener: OnceLock::new(),
      doors: Mutex::default(),
      alone: Mutex::default(),
    }
  }

  /// Hears of each chat whose worktree has changed, once that is saved. Only the first one hears of anything.
  pub fn tell(&self, listener: Listener) {
    let _ = self.listener.set(listener);
  }

  pub async fn possible(&self, project: &str) -> Possible {
    match self.start(project, None).await {
      Ok((repository, below, start)) => {
        let only = match &*below {
          "" => ":/".to_owned(),
          below => format!(":(literal){below}"),
        };
        let arguments = ["--ignored=no", "--", &only];
        match Status::read(&self.git, &repository, &arguments).await {
          Ok(status) => Possible::Possible {
            from: Beginning {
              branch: start.branch,
              commit: start.commit,
            },
            uncommitted: status.uncommitted.len() as u64,
          },
          Err(error) => Possible::Impossible(error.into()),
        }
      }
      Err(Refused::NoCommit(branch)) => Possible::Impossible(Obstacle::NoCommit { branch }),
      Err(Refused::Other(WorktreeError::Git(error))) => Possible::Impossible(error.into()),
      Err(Refused::Other(error)) => Possible::Impossible(Obstacle::Fault {
        said: error.to_string(),
      }),
    }
  }

  /// Refused at once if none can be made for this project. It is made with the first message, for its name comes from that.
  pub async fn wanted(&self, project: &str, from: Option<&str>) -> Result<Row, WorktreeError> {
    let (_, below, start) = self.start(project, from).await?;
    Ok(Row {
      project: project.into(),
      stage: Stage::Wanted,
      below,
      from_branch: start.branch,
      began: from.map(|_| start.commit).unwrap_or_default(),
      ..Row::default()
    })
  }

  pub async fn row(&self, id: WorktreeId) -> Result<Row, WorktreeError> {
    let row = self.store.read(move |look| table::find(look, id)).await?;
    row.ok_or(WorktreeError::Gone)
  }

  pub async fn chats(&self, id: WorktreeId) -> Result<Vec<ChatId>, WorktreeError> {
    Ok(self.store.read(move |look| table::chats(look, id)).await?)
  }

  async fn save(&self, row: &Row) -> Result<(), WorktreeError> {
    let new = row.clone();
    self.store.write(move |change| table::save(change, &new)).await?;
    self.tells(row.id).await
  }

  async fn tells(&self, id: WorktreeId) -> Result<(), WorktreeError> {
    if let Some(listener) = self.listener.get() {
      self.chats(id).await?.into_iter().for_each(listener);
    }
    Ok(())
  }

  async fn door(&self, repository: &Repository) -> OwnedMutexGuard<()> {
    through(&self.doors, repository.common.clone()).await
  }

  async fn alone(&self, id: WorktreeId) -> Result<(Row, OwnedMutexGuard<()>), WorktreeError> {
    let alone = through(&self.alone, id).await;
    Ok((self.row(id).await?, alone))
  }

  /// With where the project lies in its repository.
  async fn start(&self, project: &str, from: Option<&str>) -> Result<(Repository, String, Start), Refused> {
    let repository = Repository::around(&self.git, project.as_ref()).await?;
    let (top, folder) = (repository.top.clone(), PathBuf::from(project));
    let below = blocking(move || {
      let folder = PathBuf::from(plain(&folder.canonicalize()?));
      let below = folder.strip_prefix(&top).unwrap_or(Path::new(""));
      let names: Vec<_> = below.iter().map(|name| name.to_string_lossy()).collect();
      Ok(names.join("/"))
    });
    let below = below.await?;
    let git = &self.git;
    let at = git.found(&repository, &["symbolic-ref", "--quiet", "HEAD"]).await?;
    let at = at.and_then(|name| Some(name.strip_prefix("refs/heads/")?.to_owned()));
    let wanted = from.unwrap_or("HEAD");
    let Some(commit) = self.commit(&repository, wanted).await? else {
      return Err(match from {
        Some(from) => Refused::Other(WorktreeError::NoSuchCommit { from: from.into() }),
        None => Refused::NoCommit(at),
      });
    };
    let branch = match from {
      None => at,
      Some(from) => {
        // `main~1` is a commit, and no branch is called so.
        let branch = format!("refs/heads/{from}");
        let is_branch = git
          .found(&repository, &["show-ref", "--verify", "--quiet", &branch])
          .await;
        is_branch.is_ok_and(|found| found.is_some()).then(|| from.to_owned())
      }
    };
    if !below.is_empty() {
      let folder = format!("{commit}:{below}");
      let arguments = ["rev-parse", "--verify", "--quiet", &folder];
      if git.found(&repository, &arguments).await?.is_none() {
        return Err(Refused::NoCommit(branch));
      }
    }
    Ok((repository, below, Start { commit, branch }))
  }

  async fn commit(&self, repository: &Repository, of: &str) -> Result<Option<String>, GitError> {
    let of = format!("{of}^{{commit}}");
    let arguments = ["rev-parse", "--verify", "--quiet", "--end-of-options", &of];
    self.git.found(repository, &arguments).await
  }

  async fn tip(&self, repository: &Repository, branch: &str) -> Result<Option<String>, GitError> {
    self.commit(repository, &format!("refs/heads/{branch}")).await
  }

  /// From the title of the chat, or the beginning of what is said first in it. If it fails or is given up, nothing of it is
  /// left, and it can be tried again.
  pub async fn make(
    &self,
    id: WorktreeId,
    title: &str,
    chat: ChatId,
    given_up: &CancellationToken,
  ) -> Result<Row, WorktreeError> {
    let (mut row, _alone) = self.alone(id).await?;
    if row.stage == Stage::Made {
      return Ok(row);
    }
    if row.stage != Stage::Wanted {
      row = self.take_back(row).await?;
    }
    let asked_for = Some(row.began.clone()).filter(|commit| !commit.is_empty());
    let (repository, below, start) = self.start(&row.project, asked_for.as_deref()).await?;
    let wanted = Wanted {
      name: name::of(title, chat),
      commit: start.commit.clone(),
      branch: None,
    };
    let new = Row {
      below,
      began: start.commit,
      from_branch: match asked_for {
        Some(_) => row.from_branch.clone(),
        None => start.branch,
      },
      ..row.clone()
    };
    self.build(&repository, new, row, wanted, given_up).await
  }

  async fn build(
    &self,
    repository: &Repository,
    new: Row,
    before: Row,
    wanted: Wanted,
    given_up: &CancellationToken,
  ) -> Result<Row, WorktreeError> {
    let mut row = new;
    let git = self.git.until(given_up);
    let Err(error) = self.steps(&git, repository, &mut row, wanted).await else {
      return Ok(row);
    };
    if let Err(error) = self.undo(repository, &row).await {
      tracing::warn!(%error, worktree = row.id, "a worktree that was not made has left something");
      self.leave(&row).await?;
    }
    self.save(&before).await?;
    Err(error)
  }

  async fn steps(
    &self,
    git: &Git,
    repository: &Repository,
    row: &mut Row,
    wanted: Wanted,
  ) -> Result<(), WorktreeError> {
    let door = self.door(repository).await;
    let project = PathBuf::from(&row.project);
    let common = repository.common.clone();
    let place = blocking(move || {
      let place = folder::place(&project)?;
      folder::leave_out(&common)?;
      Ok(place)
    })
    .await?;
    let references = git.lines(repository, &["for-each-ref", "--format=%(refname)"]).await?;
    let taken = Taken::by(references.iter().map(String::as_str));
    for name in numbered(&wanted.name) {
      let is_free = wanted.branch.is_some() || !taken.has(&name);
      let (place, free) = (place.clone(), name.clone());
      let reserved = async || blocking(move || folder::reserve(&place, &free)).await;
      let Some(top) = (if is_free { reserved().await? } else { None }) else {
        continue;
      };
      (row.stage, row.top) = (Stage::Making, top.to_string_lossy().into_owned());
      row.branch = wanted.branch.clone().unwrap_or(name);
      row.mark = unique().map_err(GitError::from)?;
      self.save(row).await?;
      if wanted.branch.is_none() && !self.new_branch(git, repository, &row.branch, &wanted.commit).await? {
        // Somebody else has just made it, through another folder of the repository or without us.
        blocking(move || Ok(fs::remove_dir(&top)?)).await?;
        continue;
      }
      break;
    }
    let add = ["worktree", "add", "--quiet", "--no-checkout", &row.top, &row.branch];
    git.lines(repository, &add).await?;
    let (top, mark) = (PathBuf::from(&row.top), row.mark.clone());
    let own = blocking(move || {
      let own = own_of(&top)?.ok_or_else(|| GitError::fault("the new worktree is not there"))?;
      fs::write(own.join(MARK), mark)?;
      Ok((top, own))
    });
    let (top, own) = own.await?;
    drop(door);
    let mut worktree = repository.in_worktree(&top, &own);
    if has_link_to_a_share(git, repository, &wanted.commit).await? {
      // Then each link is a small file with its target in it, as where nobody has the right to make one.
      worktree
        .taken_away
        .push(("core.symlinks".to_owned(), "false".to_owned()));
    }
    git
      .lines(&worktree, &["reset", "--hard", "--quiet", "--no-recurse-submodules"])
      .await?;
    (row.stage, row.last) = (Stage::Made, wanted.commit);
    self.save(row).await
  }

  /// `false` if there is one of this name by now.
  async fn new_branch(&self, git: &Git, repository: &Repository, name: &str, commit: &str) -> Result<bool, GitError> {
    let branch = format!("refs/heads/{name}");
    // It may not be there, and git looks at that and makes it in one go.
    let nothing = "0".repeat(commit.len());
    let made = git.lines(repository, &["update-ref", &branch, commit, &nothing]).await;
    match made {
      Ok(_) => Ok(true),
      Err(GitError::Stopped) => Err(GitError::Stopped),
      Err(error) => match self.tip(repository, name).await? {
        Some(_) => Ok(false),
        None => Err(error),
      },
    }
  }

  async fn take_back(&self, row: Row) -> Result<Row, WorktreeError> {
    let repository = Repository::around(&self.git, row.project.as_ref()).await?;
    match row.stage {
      Stage::Making => {
        self.undo(&repository, &row).await?;
        let mut before = Row {
          stage: if row.last.is_empty() {
            Stage::Wanted
          } else {
            Stage::Removed
          },
          ..row
        };
        if before.stage == Stage::Wanted {
          (before.top, before.branch, before.mark) = Default::default();
        }
        self.save(&before).await?;
        Ok(before)
      }
      _ => Err(WorktreeError::Gone),
    }
  }

  /// Nobody has worked in it yet, so all that is in it came from the branch.
  async fn undo(&self, repository: &Repository, row: &Row) -> Result<(), WorktreeError> {
    if row.stage != Stage::Making {
      return Ok(());
    }
    let _door = self.door(repository).await;
    let (top, common) = (PathBuf::from(&row.top), repository.common.clone());
    blocking(move || {
      let own = own_that_names(&common, &top);
      let is_empty = || fs::read_dir(&top).is_ok_and(|mut inside| inside.next().is_none());
      if own.is_some() || is_empty() {
        folder::clear(&top)?;
      }
      // Git had only begun with it if it does not say yet to which folder it belongs.
      let begun = top.file_name().map(|name| common.join("worktrees").join(name));
      let begun = begun.filter(|begun| folder::is_folder(begun) && !begun.join("gitdir").exists());
      for own in own.into_iter().chain(begun) {
        folder::clear(&own)?;
      }
      Ok(())
    })
    .await?;
    if self.tip(repository, &row.branch).await?.as_ref() == Some(&row.began) {
      self.remove_branch(repository, &row.branch).await?;
    }
    Ok(())
  }

  /// A folder that cannot go now is no reason to keep the chat from going on.
  async fn leave(&self, row: &Row) -> Result<(), WorktreeError> {
    let left = Row {
      stage: Stage::Left,
      aside: row.top.clone(),
      ..row.clone()
    };
    self.store.write(move |change| table::add(change, &left)).await?;
    Ok(())
  }

  /// Only if another branch has all of it, and nobody works on it somewhere else. `true` if it is gone.
  async fn remove_branch(&self, repository: &Repository, name: &str) -> Result<bool, WorktreeError> {
    let (git, branch) = (&self.git, format!("refs/heads/{name}"));
    let Some(tip) = self.tip(repository, name).await? else {
      return Ok(true);
    };
    let worktrees = git.lines(repository, &["worktree", "list", "--porcelain"]).await?;
    if worktrees
      .iter()
      .any(|line| line.strip_prefix("branch ") == Some(&*branch))
    {
      return Ok(false);
    }
    let arguments = [
      "for-each-ref",
      "--format=%(symref) %(refname) %(objectname)",
      "--contains",
      &tip,
      "refs/heads",
      "refs/remotes",
    ];
    let holding = git.lines(repository, &arguments).await?;
    let mut holding = holding
      .iter()
      .filter_map(|line| line.strip_prefix(' ')?.split_once(' '));
    let Some((other, at)) = holding.find(|(other, _)| *other != branch) else {
      return Ok(false);
    };
    // In one go: otherwise two branches that hold the same could each go because of the other.
    let all = format!("start\nverify {other} {at}\ndelete {branch} {tip}\nprepare\ncommit\n");
    let removed = git
      .each(repository, &["update-ref", "--stdin"], &all, |_| ())
      .await
      .inspect_err(|error| tracing::warn!(%error, name, "a branch stays although it is merged"));
    Ok(removed.is_ok())
  }

  pub async fn stand(&self, row: &Row) -> Result<Stand, WorktreeError> {
    let stand = match row.stage {
      Stage::Wanted | Stage::Making => return Ok(Stand::NotMade),
      Stage::Removing | Stage::Removed | Stage::Left => return Ok(Stand::Gone),
      Stage::Made => self.found(row).await?,
    };
    Ok(match stand {
      Found::Here(repository) => match look::contents(&self.git, &repository, row).await {
        Ok(contents) => {
          self.remember(&repository, row, &contents).await?;
          Stand::There(contents)
        }
        Err(error) => Stand::Unknown(error.into()),
      },
      Found::Gone => Stand::Gone,
      Found::Replaced => Stand::Replaced,
      Found::Forgotten => Stand::Forgotten,
      Found::Unknown(error) => Stand::Unknown(error.into()),
    })
  }

  /// If the branch is deleted later, its work can still be found by this. An agent can also have given it another name.
  async fn remember(&self, repository: &Repository, row: &Row, contents: &Contents) -> Result<(), WorktreeError> {
    let Some(branch) = contents.branch.clone() else {
      return Ok(());
    };
    let is_renamed = branch != row.branch;
    if is_renamed && self.tip(repository, &row.branch).await?.is_some() || !is_renamed && contents.commit == row.last {
      return Ok(());
    }
    let (id, last) = (row.id, contents.commit.clone());
    let remember = move |change: &Transaction| table::remember(change, id, &branch, &last);
    self.store.write(remember).await?;
    match is_renamed {
      true => self.tells(id).await,
      false => Ok(()),
    }
  }

  /// For whoever is about to work in it. Git is not asked, for this comes before each turn.
  pub async fn is_there(&self, id: WorktreeId) -> Result<(), WorktreeError> {
    let row = self.row(id).await?;
    let is_made = row.stage == Stage::Made;
    match self.other_than_ours(&row).await {
      Ok(None) if is_made => Ok(()),
      Err(error) if is_made => Err(error.into()),
      _ => Err(WorktreeError::NotThere {
        folder: row.shown().folder,
      }),
    }
  }

  async fn found(&self, row: &Row) -> Result<Found, WorktreeError> {
    match self.other_than_ours(row).await {
      Ok(None) => {}
      Ok(Some(found)) => return Ok(found),
      Err(error) => return Ok(Found::Unknown(error)),
    }
    Ok(match Repository::at(&self.git, row.top.as_ref()).await {
      Ok(repository) => Found::Here(repository),
      Err(error) => Found::Unknown(error),
    })
  }

  async fn other_than_ours(&self, row: &Row) -> Result<Option<Found>, GitError> {
    let (top, mark) = (PathBuf::from(&row.top), row.mark.clone());
    let look = move || {
      if top.symlink_metadata().is_err() {
        return Ok(Some(Found::Gone));
      }
      if !folder::is_itself(&top) || !top.join(".git").symlink_metadata().is_ok_and(|git| git.is_file()) {
        return Ok(Some(Found::Replaced));
      }
      let Some(own) = own_of(&top)? else {
        return Ok(Some(Found::Forgotten));
      };
      let is_ours = fs::read_to_string(own.join(MARK)).is_ok_and(|there| there == mark);
      Ok((!is_ours).then_some(Found::Replaced))
    };
    blocking(look).await
  }

  /// Nobody may work in it any more. `seen` is what the person was told of it. Gives the branches on which something is that is
  /// nowhere else.
  pub async fn remove(&self, id: WorktreeId, seen: &str) -> Result<Vec<String>, WorktreeError> {
    let (row, _alone) = self.alone(id).await?;
    let found = match row.stage {
      Stage::Made => self.found(&row).await?,
      Stage::Making => return self.take_back(row).await.map(|_| Vec::new()),
      Stage::Wanted | Stage::Removing | Stage::Removed | Stage::Left => return Ok(Vec::new()),
    };
    match found {
      Found::Here(repository) => self.remove_folder(&repository, row, seen).await,
      Found::Forgotten => Err(WorktreeError::Forgotten { folder: row.top }),
      Found::Unknown(error) => Err(error.into()),
      Found::Gone | Found::Replaced => {
        // What lies there now is somebody else's.
        let branches = match Repository::around(&self.git, row.project.as_ref()).await {
          Ok(repository) => {
            let _door = self.door(&repository).await;
            self.forget_own(&repository, &row).await?
          }
          Err(_) => Vec::new(),
        };
        let removed = Row {
          stage: Stage::Removed,
          ..row
        };
        self.save(&removed).await?;
        Ok(branches)
      }
    }
  }

  async fn remove_folder(
    &self,
    repository: &Repository,
    mut row: Row,
    seen: &str,
  ) -> Result<Vec<String>, WorktreeError> {
    let _door = self.door(repository).await;
    let contents = look::contents(&self.git, repository, &row).await?;
    if contents.seen != seen {
      return Err(WorktreeError::ChangedSince);
    }
    self.holds_no_other(repository).await?;
    let top = PathBuf::from(&row.top);
    let aside = top.with_file_name(format!(".gone-{}", row.mark));
    (row.stage, row.aside) = (Stage::Removing, aside.to_string_lossy().into_owned());
    if let Some(tip) = self.tip(repository, &row.branch).await? {
      row.last = tip;
    }
    self.save(&row).await?;
    let (from, to) = (top.clone(), aside.clone());
    let set_aside = blocking(move || Ok(folder::set_aside(&from, &to).map_err(|error| error.to_string())));
    if let Err(why) = set_aside.await? {
      (row.stage, row.aside) = (Stage::Made, String::new());
      self.save(&row).await?;
      return Err(WorktreeError::InUse {
        folder: row.top,
        why: told::without_number(&why),
      });
    }
    // From here on it is the repository of the project that is asked: the folder of this one is gone.
    let project = Repository::around(&self.git, row.project.as_ref()).await?;
    let mut branches = self.finish_removing(&project, &row).await?;
    let elsewhere = contents
      .branch
      .filter(|now| *now != row.branch && contents.unmerged > 0);
    branches.extend(elsewhere);
    Ok(branches)
  }

  /// Another one in it would go with it, and nobody has said what is in that.
  async fn holds_no_other(&self, repository: &Repository) -> Result<(), WorktreeError> {
    let (top, common) = (repository.top.clone(), repository.common.clone());
    let inner = blocking(move || {
      let inner = tops(&common).into_iter().map(|(_, other)| other);
      let is_in_it = |other: &PathBuf| !is_same(other, &top) && small(other).starts_with(small(&top)) && other.exists();
      Ok(inner.filter(is_in_it).min())
    });
    match inner.await? {
      Some(folder) => Err(WorktreeError::HoldsAnother {
        folder: folder.to_string_lossy().into_owned(),
      }),
      None => Ok(()),
    }
  }

  /// In the middle of a rebase, or after a `git checkout` of a commit, there can be some that no branch has.
  async fn keep_commits(
    &self,
    repository: &Repository,
    name: &str,
    commit: &str,
  ) -> Result<Option<String>, WorktreeError> {
    let arguments = [
      "for-each-ref",
      "--format=%(refname)",
      "--contains",
      commit,
      "refs/heads",
      "refs/remotes",
    ];
    if !self.git.lines(repository, &arguments).await?.is_empty() {
      return Ok(None);
    }
    let references = self
      .git
      .lines(repository, &["for-each-ref", "--format=%(refname)"])
      .await?;
    let taken = Taken::by(references.iter().map(String::as_str));
    for name in numbered(name).filter(|name| !taken.has(name)) {
      if self.new_branch(&self.git, repository, &name, commit).await? {
        return Ok(Some(name));
      }
    }
    Ok(None)
  }

  /// The folder is aside already.
  async fn finish_removing(&self, repository: &Repository, row: &Row) -> Result<Vec<String>, WorktreeError> {
    let branches = self.forget_own(repository, row).await?;
    let removed = Row {
      stage: Stage::Removed,
      aside: String::new(),
      ..row.clone()
    };
    let left = Row {
      stage: Stage::Left,
      ..row.clone()
    };
    let both = move |change: &Transaction| {
      table::save(change, &removed)?;
      table::add(change, &left)
    };
    let left = self.store.write(both).await?;
    self.tells(row.id).await?;
    // A large one takes its time, and the person need not wait for that.
    tokio::spawn(clear_left(self.store.clone(), left, row.aside.clone()));
    Ok(branches)
  }

  /// Its part of `.git`, which nobody but us removes: `git worktree prune` would also take those of a disk that is not there today.
  /// Its branch goes with it if another one has all of it. Gives those that stay.
  async fn forget_own(&self, repository: &Repository, row: &Row) -> Result<Vec<String>, WorktreeError> {
    let mut branches = Vec::new();
    if let Some((own, commit)) = self.own_part(repository, row).await? {
      if let Some(commit) = commit {
        branches.extend(self.keep_commits(repository, &row.branch, &commit).await?);
      }
      blocking(move || Ok(folder::clear(&own)?)).await?;
    }
    if !self.remove_branch(repository, &row.branch).await? {
      branches.push(row.branch.clone());
    }
    Ok(branches)
  }

  /// With the commit that it is at if it is at no branch.
  async fn own_part(
    &self,
    repository: &Repository,
    row: &Row,
  ) -> Result<Option<(PathBuf, Option<String>)>, WorktreeError> {
    let (common, mark, top) = (repository.common.clone(), row.mark.clone(), PathBuf::from(&row.top));
    let find = blocking(move || {
      let is_ours = |own: &Path| fs::read_to_string(own.join(MARK)).is_ok_and(|there| there == mark);
      let ours = tops(&common).into_iter().find(|(own, _)| is_ours(own));
      // Somebody can have moved it, and works on there.
      let ours = ours.filter(|(_, there)| is_same(there, &top) || !there.exists());
      Ok(ours.map(|(own, _)| {
        let head = fs::read_to_string(own.join("HEAD")).unwrap_or_default();
        let commit = head.trim_end().to_owned();
        let is_one = commit.len() >= 40 && commit.bytes().all(|letter| letter.is_ascii_hexdigit());
        (own, is_one.then_some(commit))
      }))
    });
    Ok(find.await?)
  }

  /// Makes it again. Nothing happens if it is there.
  pub async fn restore(&self, id: WorktreeId, given_up: &CancellationToken) -> Result<Row, WorktreeError> {
    let (mut row, _alone) = self.alone(id).await?;
    if row.stage == Stage::Making {
      row = self.take_back(row).await?;
    }
    match row.stage {
      Stage::Wanted | Stage::Left | Stage::Making => return Err(WorktreeError::Gone),
      Stage::Removing | Stage::Removed => {}
      Stage::Made => match self.found(&row).await? {
        Found::Here(_) => return Ok(row),
        Found::Unknown(error) => return Err(error.into()),
        Found::Forgotten => return self.connect(row).await,
        Found::Gone | Found::Replaced => {}
      },
    }
    let repository = Repository::around(&self.git, row.project.as_ref()).await?;
    if let Some((own, commit)) = self.own_part(&repository, &row).await? {
      let _door = self.door(&repository).await;
      if let Some(commit) = commit {
        self.keep_commits(&repository, &row.branch, &commit).await?;
      }
      blocking(move || Ok(folder::clear(&own)?)).await?;
    }
    let branch = format!("branch refs/heads/{}", row.branch);
    let worktrees = self
      .git
      .lines(&repository, &["worktree", "list", "--porcelain"])
      .await?;
    let is_in_use = worktrees.contains(&branch);
    let tip = self.tip(&repository, &row.branch).await?;
    let is_there = tip.is_some();
    let commit = match tip {
      Some(tip) => tip,
      None => {
        let last = self.commit(&repository, &row.last).await?;
        last.ok_or_else(|| WorktreeError::BranchGone {
          branch: row.branch.clone(),
        })?
      }
    };
    let wanted = Wanted {
      name: row.branch.clone(),
      commit,
      branch: (is_there && !is_in_use).then(|| row.branch.clone()),
    };
    let before = Row {
      stage: Stage::Removed,
      ..row.clone()
    };
    self.build(&repository, row, before, wanted, given_up).await
  }

  /// Git has forgotten the folder, but what is not committed is still in it. So it gets a new part of `.git`, and only that.
  async fn connect(&self, mut row: Row) -> Result<Row, WorktreeError> {
    let repository = Repository::around(&self.git, row.project.as_ref()).await?;
    let _door = self.door(&repository).await;
    let commit = match self.tip(&repository, &row.branch).await? {
      Some(tip) => tip,
      None => {
        let last = self.commit(&repository, &row.last).await?;
        let last = last.ok_or_else(|| WorktreeError::BranchGone {
          branch: row.branch.clone(),
        })?;
        self.new_branch(&self.git, &repository, &row.branch, &last).await?;
        last
      }
    };
    let top = PathBuf::from(&row.top);
    let beside = top.with_file_name(format!(".new-{}", row.mark));
    let new = beside.to_string_lossy().into_owned();
    // What an earlier try has left. Its own part is gone, or belongs to another folder.
    let (there, folder, common) = (top.clone(), beside.clone(), repository.common.clone());
    let clear = blocking(move || {
      folder::clear(&folder)?;
      let left = [&folder, &there]
        .into_iter()
        .filter_map(|top| own_that_names(&common, top));
      left.into_iter().try_for_each(|own| Ok(folder::clear(&own)?))
    });
    clear.await?;
    let git = &self.git;
    let arguments = ["worktree", "add", "--quiet", "--no-checkout", &new, &row.branch];
    if let Err(error) = git.lines(&repository, &arguments).await {
      // The branch is in use somewhere else, so this one goes on from the same commit without a branch.
      tracing::info!(%error, worktree = row.id, "a worktree is connected without its branch");
      let arguments = ["worktree", "add", "--quiet", "--no-checkout", "--detach", &new, &commit];
      git.lines(&repository, &arguments).await?;
    }
    let (there, mark) = (top.clone(), row.mark.clone());
    let own = blocking(move || {
      let own = own_of(&beside)?.ok_or_else(|| GitError::fault("the new worktree is not there"))?;
      fs::write(own.join(MARK), mark)?;
      let git = there.join(".git").to_string_lossy().replace('\\', "/");
      fs::write(own.join("gitdir"), format!("{git}\n"))?;
      fs::copy(beside.join(".git"), there.join(".git"))?;
      folder::clear(&beside)?;
      Ok(own)
    });
    let worktree = repository.in_worktree(&top, &own.await?);
    git.lines(&worktree, &["reset", "--quiet"]).await?;
    row.last = commit;
    self.save(&row).await?;
    Ok(row)
  }

  /// What the runner before this one has not finished. What cannot be done now stays for the next start.
  pub async fn finish(&self) {
    let unfinished = match self.store.read(table::unfinished).await {
      Ok(unfinished) => unfinished,
      Err(error) => return tracing::warn!(%error, "the worktrees cannot be looked through now"),
    };
    for row in unfinished {
      if let Err(error) = self.finish_one(row.id).await {
        tracing::warn!(%error, worktree = row.id, stage = ?row.stage, "a worktree is still half done");
      }
    }
  }

  async fn finish_one(&self, id: WorktreeId) -> Result<(), WorktreeError> {
    // Somebody may have been quicker, for the chats can be used already.
    let (mut row, _alone) = self.alone(id).await?;
    match row.stage {
      Stage::Making => self.take_back(row).await.map(drop),
      Stage::Left if row.top == row.aside => {
        let repository = Repository::around(&self.git, row.project.as_ref()).await?;
        row.stage = Stage::Making;
        self.undo(&repository, &row).await?;
        Ok(self.store.write(move |change| table::forget(change, id)).await?)
      }
      Stage::Left => {
        clear_left(self.store.clone(), id, row.aside).await;
        Ok(())
      }
      Stage::Removing if !Path::new(&row.aside).exists() && Path::new(&row.top).exists() => {
        (row.stage, row.aside) = (Stage::Made, String::new());
        self.save(&row).await
      }
      Stage::Removing => {
        let repository = Repository::around(&self.git, row.project.as_ref()).await?;
        let _door = self.door(&repository).await;
        self.finish_removing(&repository, &row).await.map(drop)
      }
      Stage::Wanted | Stage::Made | Stage::Removed => Ok(()),
    }
  }

  pub async fn forget_unused(&self) -> Result<(), WorktreeError> {
    Ok(self.store.write(table::forget_unused).await?)
  }

  /// The project of the worktree with this folder.
  pub async fn project_of(&self, folder: &str) -> Result<Option<String>, WorktreeError> {
    let folder = folder.to_owned();
    let of = move |look: &rusqlite::Connection| table::project_of(look, &folder);
    Ok(self.store.read(of).await?)
  }
}

/// Not every version of git makes such a link without a look at where it leads, and Windows then sends the sign-in there.
async fn has_link_to_a_share(git: &Git, repository: &Repository, commit: &str) -> Result<bool, GitError> {
  let arguments = ["config", "--type=bool", "--get", "core.symlinks"];
  if git.found(repository, &arguments).await?.as_deref() == Some("false") {
    return Ok(false);
  }
  let mut links = String::new();
  let add = |line: &str| {
    if let Some((about, _)) = line.split_once('\t')
      && let Some(number) = about.strip_prefix("120000 blob ")
    {
      links.push_str(number);
      links.push('\n');
    }
  };
  git.each(repository, &["ls-tree", "-r", commit], "", add).await?;
  if links.is_empty() {
    return Ok(false);
  }
  let mut found = false;
  let look = |line: &str| {
    let line = line.replace('/', r"\");
    found |= line.starts_with(r"\\") || line.starts_with(r"\??\");
  };
  git.each(repository, &["cat-file", "--batch"], &links, look).await?;
  Ok(found)
}

async fn through<By: Eq + Hash>(doors: &Mutex<Doors<By>>, by: By) -> OwnedMutexGuard<()> {
  let door = {
    let mut doors = doors.lock().unwrap_or_else(PoisonError::into_inner);
    doors.entry(by).or_default().clone()
  };
  door.lock_owned().await
}

/// What cannot go now is left for the next runner.
async fn clear_left(store: Arc<Store>, id: WorktreeId, aside: String) {
  let cleared = async {
    blocking(move || Ok(folder::clear(aside.as_ref())?)).await?;
    let forget = store.write(move |change| table::forget(change, id));
    Ok::<_, WorktreeError>(forget.await?)
  };
  if let Err(error) = cleared.await {
    tracing::warn!(%error, "the folder of a removed worktree stays until the next start");
  }
}

struct Wanted {
  name: String,
  commit: String,
  /// One that is there already.
  branch: Option<String>,
}

enum Found {
  Here(Repository),
  Gone,
  Replaced,
  Forgotten,
  Unknown(GitError),
}

enum Refused {
  NoCommit(Option<String>),
  Other(WorktreeError),
}

impl From<GitError> for Refused {
  fn from(error: GitError) -> Self {
    Self::Other(error.into())
  }
}

impl From<Refused> for WorktreeError {
  fn from(refused: Refused) -> Self {
    match refused {
      Refused::NoCommit(_) => Self::NoCommit,
      Refused::Other(error) => error,
    }
  }
}

/// Its own part of `.git`. `None` if that is gone, or belongs to another folder: whoever copies a worktree has two that name it.
fn own_of(top: &Path) -> Result<Option<PathBuf>, GitError> {
  let workspace = Workspace::open(top, &[], None)?;
  let own = git_folder(top, |path| workspace.find(&path.to_string_lossy()).ok());
  let Some(own) = own.and_then(|own| workspace.find(&own.to_string_lossy()).ok()) else {
    return Ok(None);
  };
  let own = PathBuf::from(plain(&own.full));
  let is_its_own = named_by(&own).is_some_and(|named| is_same(&named, top));
  Ok(is_its_own.then_some(own))
}

fn own_that_names(common: &Path, top: &Path) -> Option<PathBuf> {
  let mut all = tops(common).into_iter();
  all.find(|(_, named)| is_same(named, top)).map(|(own, _)| own)
}

fn is_same(one: &Path, other: &Path) -> bool {
  small(one) == small(other)
}

fn small(path: &Path) -> PathBuf {
  path.to_string_lossy().to_lowercase().into()
}

/// Each worktree of the repository but the first: its own part of `.git`, and its folder, which need not be there.
fn tops(common: &Path) -> Vec<(PathBuf, PathBuf)> {
  let all = fs::read_dir(common.join("worktrees")).into_iter().flatten();
  let all = all.filter_map(|own| Some(own.ok()?.path()));
  all.filter_map(|own| Some((own.clone(), named_by(&own)?))).collect()
}

fn named_by(own: &Path) -> Option<PathBuf> {
  let workspace = Workspace::open(own, &[], None).ok()?;
  let line = git_line(&workspace.find("gitdir").ok()?)?;
  // Followed by hand, for nothing need be there any more.
  let mut named = PathBuf::new();
  for part in own.join(line).components() {
    match part {
      Component::ParentDir => _ = named.pop(),
      part => named.push(part),
    }
  }
  Some(named.parent()?.into())
}
