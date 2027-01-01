//! What is made or removed goes through a few steps, and the row in the database says beforehand which one is next. So the next
//! runner can finish what a crash has cut off.

use std::collections::HashMap;
use std::fs;
use std::hash::Hash;
use std::io;
use std::path::{Component, MAIN_SEPARATOR, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use rusqlite::Transaction;
use simpleharness_link::chat::ChatId;
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::worktree::{Beginning, Contents, Names, Obstacle, Stand, WorktreeId, Worktrees as Possible};
use tokio::sync::{OwnedMutexGuard, watch};
use tokio_util::sync::CancellationToken;

use crate::instructions::project::{git_folder, git_line};
use crate::keys::unique;
use crate::store::{Store, StoreError};
use crate::tools::path::{Workspace, is_on_the_network, plain};
use committed::Committed;
pub use folder::is_place;
use git::{Git, GitError};
use index::{Index, commit_has_possible_names, has_possible_names};
use look::Status;
use name::{Taken, numbered};
use repository::{Repository, blocking};
use table::{Row, Stage};

pub mod committed;
mod folder;
pub mod git;
mod index;
mod look;
mod name;
pub mod of_chats;
pub mod of_helpers;
pub mod of_projects;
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
  #[error("{}", self.told())]
  NameTaken { name: String },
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
      Self::InUse { folder, why } if cfg!(target_os = "macos") => told!("worktree.in_use_on_a_mac", folder, why),
      Self::InUse { folder, why } => told!("worktree.in_use", folder, why),
      Self::ChangedSince => told!("worktree.changed_since"),
      Self::HoldsAnother { folder } => told!("worktree.holds_another", folder),
      Self::NameTaken { name } => told!("worktree.name_taken", name),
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
  changed: watch::Sender<()>,
  /// For each repository, held while a name is taken or given back. What takes long in a new worktree goes on without it.
  doors: Mutex<Doors<PathBuf>>,
  /// Taken before the others, so that nobody makes one that somebody else removes at this moment.
  alone: Mutex<Doors<WorktreeId>>,
}

struct Start {
  repository: Repository,
  below: String,
  commit: String,
  branch: Option<String>,
}

impl Worktrees {
  pub fn new(store: Arc<Store>, data: PathBuf, program: Option<PathBuf>) -> Self {
    Self {
      git: Git::new(program, data),
      store,
      listener: OnceLock::new(),
      changed: watch::Sender::new(()),
      doors: Mutex::default(),
      alone: Mutex::default(),
    }
  }

  /// Only the first one hears of anything.
  pub fn tell(&self, listener: Listener) {
    let _ = self.listener.set(listener);
  }

  pub fn follow(&self) -> watch::Receiver<()> {
    self.changed.subscribe()
  }

  pub async fn possible(&self, project: &str) -> Possible {
    match self.start(project, None).await {
      Ok(start) => match self.uncommitted(&start, Index::changed).await {
        Ok(uncommitted) => Possible::Possible {
          from: Beginning {
            branch: start.branch,
            commit: start.commit,
          },
          uncommitted: uncommitted.count,
        },
        Err(error) => Possible::Impossible(error.into()),
      },
      Err(Refused::NoCommit(branch)) => Possible::Impossible(Obstacle::NoCommit { branch }),
      Err(Refused::Other(WorktreeError::Git(error))) => Possible::Impossible(error.into()),
      Err(Refused::Other(error)) => Possible::Impossible(Obstacle::Fault {
        said: error.to_string(),
      }),
    }
  }

  /// `silent` picks those that `git status` says nothing of.
  async fn uncommitted<I: Iterator<Item = String>>(
    &self,
    start: &Start,
    silent: impl FnOnce(Index) -> I,
  ) -> Result<Names, GitError> {
    let index = Index::read(&self.git, &start.repository, &start.below).await?;
    let mut status = Status::read(&self.git, &start.repository, &index, Some(&start.below)).await?;
    status.uncommitted.extend(silent(index));
    Ok(look::names(status.uncommitted))
  }

  /// Refused at once if none can be made for this project. It is made with the first message, for its name comes from that.
  pub async fn wanted(&self, project: &str, from: Option<&str>) -> Result<Row, WorktreeError> {
    let start = self.start(project, from).await?;
    Ok(Row {
      project: project.into(),
      stage: Stage::Wanted,
      below: start.below,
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
    self.changed.send_replace(());
    if let Some(listener) = self.listener.get() {
      self.chats(id).await?.into_iter().for_each(listener);
    }
    Ok(())
  }

  async fn door(&self, repository: &Repository) -> OwnedMutexGuard<()> {
    through(&self.doors, repository.common.clone()).await
  }

  async fn door_if(&self, repository: Option<&Repository>) -> Option<OwnedMutexGuard<()>> {
    match repository {
      Some(repository) => Some(self.door(repository).await),
      None => None,
    }
  }

  async fn alone(&self, id: WorktreeId) -> Result<(Row, OwnedMutexGuard<()>), WorktreeError> {
    let alone = through(&self.alone, id).await;
    Ok((self.row(id).await?, alone))
  }

  async fn start(&self, project: &str, from: Option<&str>) -> Result<Start, Refused> {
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
    let at = git.branch(&repository).await?;
    let wanted = from.unwrap_or("HEAD");
    let Some(commit) = git.commit(&repository, wanted).await? else {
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
    has_possible_names(git, &repository).await?;
    commit_has_possible_names(git, &repository, &commit).await?;
    Ok(Start {
      repository,
      below,
      commit,
      branch,
    })
  }

  /// Of one that is still to be made.
  pub async fn committed(&self, id: WorktreeId, given_up: &CancellationToken) -> Result<Committed, WorktreeError> {
    let row = self.row(id).await?;
    let git = self.git.until(given_up);
    let repository = Repository::around(&git, row.project.as_ref()).await?;
    let from = if row.began.is_empty() { "HEAD" } else { &row.began };
    let commit = git.commit(&repository, from).await?.ok_or(WorktreeError::NoCommit)?;
    let begins_at = (!row.began.is_empty()).then(|| {
      let number = commit.get(..7).unwrap_or(&commit);
      row.from_branch.clone().unwrap_or_else(|| number.into())
    });
    Ok(Committed::at(git, repository, &commit, begins_at).await?)
  }

  async fn tip(&self, repository: &Repository, branch: &str) -> Result<Option<String>, GitError> {
    self.git.commit(repository, &format!("refs/heads/{branch}")).await
  }

  /// If it fails or is given up, nothing of it is left, and it can be tried again.
  pub async fn make(
    &self,
    id: WorktreeId,
    title: &str,
    chat: ChatId,
    given_up: &CancellationToken,
  ) -> Result<Row, WorktreeError> {
    self.make_and_say(id, title, chat, given_up, &|_| {}).await
  }

  pub async fn make_and_say(
    &self,
    id: WorktreeId,
    title: &str,
    chat: ChatId,
    given_up: &CancellationToken,
    on_making: &(dyn Fn(&Row) + Send + Sync),
  ) -> Result<Row, WorktreeError> {
    let name = Name::OrNumbered(name::of(title, chat));
    self.make_called(id, name, given_up, on_making).await
  }

  async fn make_exactly(&self, id: WorktreeId, name: &str, given_up: &CancellationToken) -> Result<Row, WorktreeError> {
    self.make_called(id, Name::Only(name.into()), given_up, &|_| {}).await
  }

  async fn make_called(
    &self,
    id: WorktreeId,
    name: Name,
    given_up: &CancellationToken,
    on_making: &(dyn Fn(&Row) + Send + Sync),
  ) -> Result<Row, WorktreeError> {
    let (mut row, _alone) = self.alone(id).await?;
    if row.stage == Stage::Made {
      return Ok(row);
    }
    match row.stage {
      Stage::Wanted => {}
      Stage::Making => {
        let repository = Repository::around(&self.git, row.project.as_ref()).await?;
        row = self.take_back(Some(&repository), row).await?;
      }
      _ => return Err(WorktreeError::Gone),
    }
    let asked_for = Some(row.began.clone()).filter(|commit| !commit.is_empty());
    let start = self.start(&row.project, asked_for.as_deref()).await?;
    let wanted = Wanted {
      name,
      commit: start.commit.clone(),
      existing_branch: None,
    };
    let new = Row {
      below: start.below,
      began: start.commit,
      from_branch: match asked_for {
        Some(_) => row.from_branch.clone(),
        None => start.branch,
      },
      ..row.clone()
    };
    self
      .build(&start.repository, new, row, wanted, given_up, on_making)
      .await
  }

  async fn build(
    &self,
    repository: &Repository,
    new: Row,
    before: Row,
    wanted: Wanted,
    given_up: &CancellationToken,
    on_making: &(dyn Fn(&Row) + Send + Sync),
  ) -> Result<Row, WorktreeError> {
    let mut row = new;
    let git = self.git.until(given_up);
    let Err(error) = self.steps(&git, repository, &mut row, wanted, on_making).await else {
      return Ok(row);
    };
    if let Err(error) = self.undo(Some(repository), &row, CutOff::JustNow).await {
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
    on_making: &(dyn Fn(&Row) + Send + Sync),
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
    let mut names = wanted.name.tried();
    loop {
      let Some(name) = names.next() else {
        return Err(WorktreeError::NameTaken {
          name: wanted.name.first().into(),
        });
      };
      let is_free = wanted.existing_branch.is_some() || !taken.has(&name);
      let (place, free) = (place.clone(), name.clone());
      let reserved = async || blocking(move || folder::reserve(&place, &free)).await;
      let Some(top) = (if is_free { reserved().await? } else { None }) else {
        continue;
      };
      (row.stage, row.top) = (Stage::Making, top.to_string_lossy().into_owned());
      row.mark = unique().map_err(GitError::from)?;
      match &wanted.existing_branch {
        Some(branch) => row.branch.clone_from(branch),
        None => (row.branch, row.branch_mark) = (name, row.mark.clone()),
      }
      self.save(row).await?;
      if wanted.existing_branch.is_none()
        && !self
          .make_branch_if_free(git, repository, &row.branch, &wanted.commit, &row.mark)
          .await?
      {
        // Somebody else has just made it, through another folder of the repository or without us.
        blocking(move || Ok(fs::remove_dir(&top)?)).await?;
        continue;
      }
      on_making(row);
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
    let worktree = checked_out_in(git, repository, &top, &own, &wanted.commit).await?;
    git
      .lines(&worktree, &["reset", "--hard", "--quiet", "--no-recurse-submodules"])
      .await?;
    (row.stage, row.last) = (Stage::Made, wanted.commit);
    self.save(row).await
  }

  async fn make_branch_if_free(
    &self,
    git: &Git,
    repository: &Repository,
    name: &str,
    commit: &str,
    mark: &str,
  ) -> Result<bool, GitError> {
    let (branch, why) = (format!("refs/heads/{name}"), format!("simpleharness: worktree {mark}"));
    // It may not be there, and git looks at that and makes it in one go.
    let nothing = "0".repeat(commit.len());
    let make = ["update-ref", "--create-reflog", "-m", &why, &branch, commit, &nothing];
    match git.lines(repository, &make).await {
      Ok(_) => Ok(true),
      Err(GitError::Stopped) => Err(GitError::Stopped),
      Err(error) => match self.tip(repository, name).await? {
        Some(_) => Ok(false),
        None => Err(error),
      },
    }
  }

  /// The log of a branch goes with it when it is renamed, and is gone with it. The branch has to be there.
  async fn maker(&self, repository: &Repository, branch: &str, mark: &str) -> Result<Maker, GitError> {
    let branch = format!("refs/heads/{branch}");
    let arguments = [
      "log",
      "-g",
      "--no-decorate",
      "--no-mailmap",
      "--format=%gs",
      &branch,
      "--",
    ];
    let log = self.git.lines(repository, &arguments).await?;
    if !mark.is_empty() && log.iter().any(|line| line.ends_with(mark)) {
      return Ok(Maker::Us);
    }
    // Git clears it of what is older than 90 days. If it has, there is a commit before the first one that the log names.
    let before = format!("{branch}@{{{}}}", log.len());
    let before = ["rev-parse", "--verify", "--quiet", &before];
    let is_cut = async || matches!(self.git.found(repository, &before).await, Ok(Some(_)));
    Ok(match log.is_empty() || is_cut().await {
      true => Maker::Unknown,
      false => Maker::SomebodyElse,
    })
  }

  /// `None` also if somebody has made another branch of this name since.
  async fn own_tip(&self, repository: &Repository, row: &Row) -> Result<Option<String>, GitError> {
    let Some(tip) = self.tip(repository, &row.branch).await? else {
      return Ok(None);
    };
    let is_its = row.branch_mark.is_empty()
      || match self.maker(repository, &row.branch, &row.branch_mark).await? {
        Maker::Us => true,
        Maker::Unknown => self.has_in_it(repository, &tip, &row.last).await?,
        Maker::SomebodyElse => false,
      };
    Ok(is_its.then_some(tip))
  }

  async fn has_in_it(&self, repository: &Repository, tip: &str, commit: &str) -> Result<bool, GitError> {
    let Some(commit) = self.git.commit(repository, commit).await? else {
      return Ok(false);
    };
    let arguments = ["merge-base", "--is-ancestor", &commit, tip];
    Ok(self.git.found(repository, &arguments).await?.is_some())
  }

  async fn is_in_use(&self, repository: &Repository, branch: &str) -> Result<bool, GitError> {
    let branch = format!("branch refs/heads/{branch}");
    let worktrees = self.git.lines(repository, &["worktree", "list", "--porcelain"]).await?;
    Ok(worktrees.contains(&branch))
  }

  async fn goes_on_at(&self, repository: &Repository, row: &Row) -> Result<Option<Onward>, GitError> {
    let tip = self.own_tip(repository, row).await?;
    let on_branch = tip.is_some();
    let commit = match tip {
      Some(tip) => Some(tip),
      None => self.git.commit(repository, &row.last).await?,
    };
    let Some(commit) = commit else { return Ok(None) };
    commit_has_possible_names(&self.git, repository, &commit).await?;
    Ok(Some(Onward { commit, on_branch }))
  }

  async fn take_back(&self, repository: Option<&Repository>, row: Row) -> Result<Row, WorktreeError> {
    self.undo(repository, &row, CutOff::Before).await?;
    let mut before = Row {
      // What has stayed is no longer ours, and a later try must not take it for that.
      mark: String::new(),
      stage: if row.last.is_empty() {
        Stage::Wanted
      } else {
        Stage::Removed
      },
      ..row
    };
    if before.stage == Stage::Wanted {
      (before.top, before.branch, before.branch_mark) = Default::default();
    }
    self.save(&before).await?;
    Ok(before)
  }

  /// Without a repository nobody can tell whether it still is ours, and what is in it stays.
  async fn undo(&self, repository: Option<&Repository>, row: &Row, cut_off: CutOff) -> Result<(), WorktreeError> {
    if row.stage != Stage::Making {
      return Ok(());
    }
    let _door = self.door_if(repository).await;
    let made_at = if row.last.is_empty() { &row.began } else { &row.last };
    let own = match repository {
      Some(repository) => self.still_half_made(repository, row, made_at, cut_off).await?,
      None => None,
    };
    let (top, common) = (PathBuf::from(&row.top), repository.map(|its| its.common.clone()));
    blocking(move || {
      let is_empty =
        || !folder::is_through_a_link(&top) && fs::read_dir(&top).is_ok_and(|mut inside| inside.next().is_none());
      if own.is_some() || is_empty() {
        folder::clear(&top)?;
      }
      // Git had only begun with it if it does not say yet to which folder it belongs.
      let begun = common
        .zip(top.file_name())
        .map(|(common, name)| common.join("worktrees").join(name));
      let begun = begun.filter(|begun| folder::is_folder(begun) && !begun.join("gitdir").exists());
      for own in own.into_iter().chain(begun) {
        folder::clear(&own)?;
      }
      Ok(())
    })
    .await?;
    let Some(repository) = repository else { return Ok(()) };
    if self.tip(repository, &row.branch).await?.as_ref() == Some(made_at)
      && self.maker(repository, &row.branch, &row.mark).await? == Maker::Us
      && !self.is_in_use(repository, &row.branch).await?
    {
      let branch = format!("refs/heads/{}", row.branch);
      self
        .git
        .lines(repository, &["update-ref", "-d", &branch, made_at])
        .await?;
    }
    Ok(())
  }

  /// Its part of `.git`. `None` also if somebody has made another one in its place since, or has worked in it.
  async fn still_half_made(
    &self,
    repository: &Repository,
    row: &Row,
    made_at: &str,
    cut_off: CutOff,
  ) -> Result<Option<PathBuf>, WorktreeError> {
    let (common, top, mark) = (repository.common.clone(), PathBuf::from(&row.top), row.mark.clone());
    let Some(HalfMade { own, is_marked }) = blocking(move || half_made(&common, &top, &mark)).await? else {
      return Ok(None);
    };
    let head = own.file_name().unwrap_or_default().to_string_lossy();
    let head = format!("worktrees/{head}/HEAD");
    if let Some(commit) = self.git.commit(repository, &head).await? {
      let at = self.git.found(repository, &["symbolic-ref", "--quiet", &head]).await?;
      if commit != made_at || at != Some(format!("refs/heads/{}", row.branch)) {
        return Ok(None);
      }
    }
    if is_marked && cut_off == CutOff::Before {
      let was_used = self.was_used(repository, row.top.as_ref(), &own, made_at).await;
      let was_used = was_used.unwrap_or_else(|error| {
        tracing::warn!(%error, worktree = row.id, "nobody can say whether a worktree that was half made was used");
        true
      });
      if was_used {
        return Ok(None);
      }
    }
    Ok(Some(own))
  }

  async fn was_used(&self, repository: &Repository, top: &Path, own: &Path, made_at: &str) -> Result<bool, GitError> {
    let (folder, part) = (top.to_owned(), own.to_owned());
    let ready = blocking(move || {
      if folder.symlink_metadata().is_err() {
        return Ok(None);
      }
      let git = folder.join(".git");
      // It goes first when a folder is cleared, and without it git does not look at the rest.
      let has_none = git.symlink_metadata().is_err();
      if has_none {
        let part = part.to_string_lossy().replace(MAIN_SEPARATOR, "/");
        fs::write(&git, format!("gitdir: {part}\n"))?;
      }
      let has_index = part.join("index").exists();
      if !has_index {
        // Of the git that was cut off.
        folder::clear(&part.join("index.lock"))?;
      }
      Ok(Some((has_none.then_some(git), has_index)))
    });
    let Some((lent, has_index)) = ready.await? else {
      return Ok(false);
    };
    let look = async {
      let worktree = checked_out_in(&self.git, repository, top, own, made_at).await?;
      if !has_index {
        self.git.lines(&worktree, &["reset", "--quiet", "--no-refresh"]).await?;
      }
      look::was_used(&self.git, &worktree).await
    };
    let was_used = look.await;
    if let Some(git) = lent.filter(|_| !matches!(was_used, Ok(false))) {
      blocking(move || Ok(fs::remove_file(git)?)).await?;
    }
    was_used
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

  /// It stays if we have not made it, and as long as somebody else works on it.
  async fn remove_branch(&self, repository: &Repository, row: &Row) -> Result<Commits, WorktreeError> {
    let (git, name) = (&self.git, &row.branch);
    let Some(tip) = self.tip(repository, name).await? else {
      return Ok(Commits::Elsewhere);
    };
    let maker = match &*row.branch_mark {
      "" => Maker::Unknown,
      mark => self.maker(repository, name, mark).await?,
    };
    if maker == Maker::SomebodyElse {
      return Ok(Commits::Elsewhere);
    }
    let branch = format!("refs/heads/{name}");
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
      return Ok(Commits::OnlyThere);
    };
    if maker != Maker::Us || self.is_in_use(repository, name).await? {
      return Ok(Commits::Elsewhere);
    }
    // In one go: otherwise two branches that hold the same could each go because of the other.
    let all = format!("start\nverify {other} {at}\ndelete {branch} {tip}\nprepare\ncommit\n");
    let removed = git
      .each(repository, &["update-ref", "--stdin"], &all, |_| ())
      .await
      .inspect_err(|error| tracing::warn!(%error, name, "a branch stays although it is merged"));
    Ok(match removed {
      Ok(()) => Commits::Elsewhere,
      // The other one may have gone at this moment.
      Err(_) => Commits::OnlyThere,
    })
  }

  pub async fn stand(&self, row: &Row) -> Result<Stand, WorktreeError> {
    let stand = match row.stage {
      Stage::Wanted | Stage::Making => return Ok(Stand::NotMade),
      Stage::Removing | Stage::Removed | Stage::Left => return Ok(Stand::Gone),
      Stage::Made => self.found(row).await?,
    };
    Ok(match stand {
      Found::Here(repository) => match look::contents(&self.git, &repository, row).await {
        Ok((contents, why)) => {
          self.remember(&repository, row, &contents).await?;
          match why {
            None => Stand::There(contents),
            Some(why) => Stand::Unseen {
              why: why.into(),
              unseen: contents.seen,
            },
          }
        }
        Err(error) => Stand::Unknown(error.into()),
      },
      Found::Gone => Stand::Gone,
      Found::Replaced => Stand::Replaced,
      Found::Forgotten => match self.unseen(row).await {
        Ok(unseen) => Stand::Forgotten { unseen },
        Err(error) => Stand::Unknown(error.into()),
      },
      Found::Unknown(error) => Stand::Unknown(error.into()),
    })
  }

  /// `None` if it can be restored: then nobody has to lose what is not committed in it.
  async fn unseen(&self, row: &Row) -> Result<Option<String>, GitError> {
    let can_go_on = match self.repository_of(row).await? {
      Some(repository) => match self.goes_on_at(&repository, row).await {
        Err(GitError::ImpossibleName { .. }) => false,
        onward => onward?.is_some(),
      },
      None => false,
    };
    Ok((!can_go_on).then(|| row.unseen()))
  }

  async fn repository_of(&self, row: &Row) -> Result<Option<Repository>, GitError> {
    match Repository::around(&self.git, row.project.as_ref()).await {
      Err(GitError::NoRepository | GitError::Bare) => Ok(None),
      repository => repository.map(Some),
    }
  }

  /// If its branch is deleted later, its work can still be found by this. An agent can also have given it another name, or gone on
  /// with a branch that somebody else has made.
  async fn remember(&self, repository: &Repository, row: &Row, contents: &Contents) -> Result<Row, WorktreeError> {
    let mut new = row.clone();
    // A branch without a commit leads to nothing, and the last one still leads to the work.
    let Some(branch) = contents.branch.clone().filter(|_| !contents.commit.is_empty()) else {
      return Ok(new);
    };
    let is_other = branch != row.branch;
    if is_other && self.tip(repository, &row.branch).await?.is_some() {
      return Ok(new);
    }
    if self.maker(repository, &branch, &row.branch_mark).await? == Maker::SomebodyElse {
      new.branch_mark = String::new();
    }
    (new.branch, new.last) = (branch, contents.commit.clone());
    if new == *row {
      return Ok(new);
    }
    let remembered = new.clone();
    let remember = move |change: &Transaction| table::remember(change, &remembered);
    self.store.write(remember).await?;
    if is_other {
      self.tells(row.id).await?;
    }
    Ok(new)
  }

  /// Git is not asked, for this comes before each turn.
  pub async fn still_there(&self, id: WorktreeId) -> Result<Row, WorktreeError> {
    let row = self.row(id).await?;
    let is_made = row.stage == Stage::Made;
    match self.other_than_ours(&row).await {
      Ok(None) if is_made => Ok(row),
      Err(error) if is_made => Err(error.into()),
      _ => Err(WorktreeError::NotThere {
        folder: row.shown().folder,
      }),
    }
  }

  pub async fn is_replaced(&self, row: &Row) -> Result<bool, WorktreeError> {
    Ok(matches!(self.other_than_ours(row).await?, Some(Found::Replaced)))
  }

  async fn found(&self, row: &Row) -> Result<Found, WorktreeError> {
    match self.other_than_ours(row).await {
      Ok(None) => {}
      Ok(Some(found)) => return Ok(found),
      Err(error) => return Ok(Found::Unknown(error)),
    }
    Ok(match Repository::at(&self.git, row.top.as_ref()).await {
      Ok(repository) => Found::Here(repository),
      // Something is missing in the one of the project.
      Err(GitError::NoRepository) => Found::Forgotten,
      Err(error) => Found::Unknown(error),
    })
  }

  async fn other_than_ours(&self, row: &Row) -> Result<Option<Found>, GitError> {
    let (top, mark) = (PathBuf::from(&row.top), row.mark.clone());
    blocking(move || other_than(&top, &mark)).await
  }

  /// Nobody may work in it any more.
  pub async fn remove(&self, id: WorktreeId, seen: &str) -> Result<Vec<String>, WorktreeError> {
    let (row, _alone) = self.alone(id).await?;
    let found = match row.stage {
      Stage::Made => self.found(&row).await?,
      Stage::Making => return self.give_up_making(row).await.map(|()| Vec::new()),
      Stage::Wanted | Stage::Removing | Stage::Removed | Stage::Left => return Ok(Vec::new()),
    };
    match found {
      Found::Here(worktree) => {
        // Once the folder of this one is gone, it is the project that git is asked in. That one can be damaged and this one not.
        let project = self.repository_of(&row).await?;
        let _door = self.door_if(project.as_ref()).await;
        let (contents, _) = look::contents(&self.git, &worktree, &row).await?;
        if contents.seen != seen {
          return Err(WorktreeError::ChangedSince);
        }
        self.holds_no_other(&worktree, &row).await?;
        let mut row = self.remember(&worktree, &row, &contents).await?;
        if let Some(tip) = self.own_tip(&worktree, &row).await? {
          row.last = tip;
        }
        let is_not_looked_at = |now: &String| *now != row.branch || project.is_none();
        let stays = contents
          .branch
          .filter(|now| contents.unmerged > 0 && is_not_looked_at(now));
        let mut branches = self.remove_folder(project.as_ref(), row).await?;
        branches.extend(stays);
        Ok(branches)
      }
      Found::Forgotten => match self.unseen(&row).await? {
        None => Err(WorktreeError::Forgotten { folder: row.top }),
        Some(unseen) if unseen != seen => Err(WorktreeError::ChangedSince),
        Some(_) => {
          let project = self.repository_of(&row).await?;
          let _door = self.door_if(project.as_ref()).await;
          if let Some(project) = &project {
            self.holds_no_other(project, &row).await?;
          }
          self.remove_folder(project.as_ref(), row).await
        }
      },
      Found::Unknown(error) => Err(error.into()),
      Found::Gone | Found::Replaced => {
        // What lies there now is somebody else's.
        let branches = match Repository::around(&self.git, row.project.as_ref()).await {
          Ok(repository) => {
            let _door = self.door(&repository).await;
            self.forget(&repository, &row).await?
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

  /// Nobody was asked about its branch, so that stays, also if another one has all of it.
  pub async fn forget_gone(&self, id: WorktreeId) -> Result<(), WorktreeError> {
    let (row, _alone) = self.alone(id).await?;
    match row.stage {
      Stage::Made => {}
      Stage::Wanted | Stage::Making => return Err(WorktreeError::ChangedSince),
      Stage::Removing | Stage::Removed | Stage::Left => return Ok(()),
    }
    let Some(Found::Gone | Found::Replaced) = self.other_than_ours(&row).await? else {
      return Err(WorktreeError::ChangedSince);
    };
    if let Ok(repository) = Repository::around(&self.git, row.project.as_ref()).await {
      let _door = self.door(&repository).await;
      self.forget_own_part(&repository, &row).await?;
    }
    let removed = Row {
      stage: Stage::Removed,
      ..row
    };
    self.save(&removed).await
  }

  /// All of it lies in the project or in its repository. If those are gone, there is nothing to be taken back.
  async fn give_up_making(&self, row: Row) -> Result<(), WorktreeError> {
    let project = PathBuf::from(&row.project);
    let is_gone = blocking(move || {
      let looked = fs::metadata(project);
      Ok(looked.is_err_and(|error| error.kind() == io::ErrorKind::NotFound))
    });
    let repository = match is_gone.await? {
      true => None,
      false => self.repository_of(&row).await?,
    };
    self.take_back(repository.as_ref(), row).await.map(drop)
  }

  async fn remove_folder(&self, project: Option<&Repository>, mut row: Row) -> Result<Vec<String>, WorktreeError> {
    let top = PathBuf::from(&row.top);
    let aside = top.with_file_name(format!(".gone-{}", row.mark));
    (row.stage, row.aside) = (Stage::Removing, aside.to_string_lossy().into_owned());
    self.save(&row).await?;
    let set_aside = blocking(move || Ok(folder::set_aside(&top, &aside).map_err(|error| error.to_string())));
    if let Err(why) = set_aside.await? {
      (row.stage, row.aside) = (Stage::Made, String::new());
      self.save(&row).await?;
      return Err(WorktreeError::InUse {
        folder: row.top,
        why: told::without_number(&why),
      });
    }
    self.finish_removing(project, &row).await
  }

  /// Another one in it would go with it, and nobody has said what is in that.
  async fn holds_no_other(&self, repository: &Repository, row: &Row) -> Result<(), WorktreeError> {
    let (top, common) = (PathBuf::from(&row.top), repository.common.clone());
    let inner = blocking(move || {
      let inner = parts(&common).into_iter().map(|part| part.top);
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
    row: &Row,
    own: &Path,
  ) -> Result<Option<String>, WorktreeError> {
    // Not from the file `HEAD`: where the references are in a table it always says the same.
    let head = own.file_name().unwrap_or_default().to_string_lossy();
    let Some(commit) = self.git.commit(repository, &format!("worktrees/{head}/HEAD")).await? else {
      return Ok(None);
    };
    let arguments = [
      "for-each-ref",
      "--format=%(refname)",
      "--contains",
      &commit,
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
    for name in numbered(&row.branch).filter(|name| !taken.has(name)) {
      if self
        .make_branch_if_free(&self.git, repository, &name, &commit, &row.mark)
        .await?
      {
        return Ok(Some(name));
      }
    }
    Ok(None)
  }

  /// The folder is aside already.
  async fn finish_removing(&self, repository: Option<&Repository>, row: &Row) -> Result<Vec<String>, WorktreeError> {
    let branches = match repository {
      Some(repository) => self.forget(repository, row).await?,
      None => Vec::new(),
    };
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

  async fn forget(&self, repository: &Repository, row: &Row) -> Result<Vec<String>, WorktreeError> {
    let mut branches: Vec<_> = self.forget_own_part(repository, row).await?.into_iter().collect();
    if self.remove_branch(repository, row).await? == Commits::OnlyThere {
      branches.push(row.branch.clone());
    }
    Ok(branches)
  }

  /// Nobody but us removes it: `git worktree prune` would also take those of a disk that is not there today.
  async fn forget_own_part(&self, repository: &Repository, row: &Row) -> Result<Option<String>, WorktreeError> {
    let (common, mark, top) = (repository.common.clone(), row.mark.clone(), PathBuf::from(&row.top));
    let find = blocking(move || {
      let is_ours = |part: &Part| fs::read_to_string(part.own.join(MARK)).is_ok_and(|there| there == mark);
      let ours = parts(&common).into_iter().find(is_ours);
      // Somebody can have moved it, and works on there.
      Ok(ours.filter(|part| is_same(&part.top, &top) || !part.top.exists()))
    });
    let Some(Part { own, .. }) = find.await? else {
      return Ok(None);
    };
    let kept = self.keep_commits(repository, row, &own).await?;
    blocking(move || Ok(folder::clear(&own)?)).await?;
    Ok(kept)
  }

  pub async fn restore(&self, id: WorktreeId, given_up: &CancellationToken) -> Result<Row, WorktreeError> {
    let (mut row, _alone) = self.alone(id).await?;
    if row.stage == Stage::Making {
      let repository = Repository::around(&self.git, row.project.as_ref()).await?;
      row = self.take_back(Some(&repository), row).await?;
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
    let door = self.door(&repository).await;
    self.forget_own_part(&repository, &row).await?;
    drop(door);
    let Some(Onward { commit, on_branch }) = self.goes_on_at(&repository, &row).await? else {
      return Err(WorktreeError::BranchGone { branch: row.branch });
    };
    let is_free = on_branch && !self.is_in_use(&repository, &row.branch).await?;
    let wanted = Wanted {
      // An agent can have given it one with a slash, and that is no folder.
      name: Name::OrNumbered(name::of(&row.branch, id)),
      commit: commit.clone(),
      existing_branch: is_free.then(|| row.branch.clone()),
    };
    let before = Row {
      stage: match row.stage {
        Stage::Made => Stage::Made,
        _ => Stage::Removed,
      },
      ..row.clone()
    };
    row.last = commit;
    self.build(&repository, row, before, wanted, given_up, &|_| {}).await
  }

  /// Git has forgotten the folder, but what is not committed is still in it. So it gets a new part of `.git`, and only that.
  async fn connect(&self, mut row: Row) -> Result<Row, WorktreeError> {
    let repository = Repository::around(&self.git, row.project.as_ref()).await?;
    let _door = self.door(&repository).await;
    let Some(Onward { commit, on_branch }) = self.goes_on_at(&repository, &row).await? else {
      return Err(WorktreeError::BranchGone { branch: row.branch });
    };
    let git = &self.git;
    let has_branch = on_branch
      || self
        .make_branch_if_free(git, &repository, &row.branch, &commit, &row.mark)
        .await?;
    if has_branch && !on_branch {
      row.branch_mark.clone_from(&row.mark);
    }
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
    // If the branch is in use somewhere else, or another one by now, it goes on from the same commit without one.
    let arguments = match has_branch && !self.is_in_use(&repository, &row.branch).await? {
      true => vec!["worktree", "add", "--quiet", "--no-checkout", &new, &row.branch],
      false => vec!["worktree", "add", "--quiet", "--no-checkout", "--detach", &new, &commit],
    };
    git.lines(&repository, &arguments).await?;
    let (there, mark) = (top.clone(), row.mark.clone());
    let own = blocking(move || {
      let own = own_of(&beside)?.ok_or_else(|| GitError::fault("the new worktree is not there"))?;
      fs::write(own.join(MARK), mark)?;
      let git = there.join(".git").to_string_lossy().replace(MAIN_SEPARATOR, "/");
      fs::write(own.join("gitdir"), format!("{git}\n"))?;
      fs::copy(beside.join(".git"), there.join(".git"))?;
      folder::clear(&beside)?;
      Ok(own)
    });
    let worktree = repository.in_new_worktree(&top, &own.await?);
    // Not in one go: `reset` would follow the `.git` of each submodule.
    git.lines(&worktree, &["reset", "--quiet", "--no-refresh"]).await?;
    let refresh = ["update-index", "-q", "--ignore-submodules", "--refresh"];
    if let Err(error) = git.lines(&worktree, &refresh).await {
      tracing::debug!(%error, worktree = row.id, "some files of a worktree are changed");
    }
    row.last = commit;
    self.save(&row).await?;
    Ok(row)
  }

  /// What cannot be done now stays for the next start.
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
      Stage::Making => {
        let repository = Repository::around(&self.git, row.project.as_ref()).await?;
        let row = self.take_back(Some(&repository), row).await?;
        // Nobody makes this one later: the call that wanted it is gone.
        if row.stage == Stage::Wanted && !self.made_by_chats(id).await?.is_empty() {
          self.store.write(move |change| table::forget(change, id)).await?;
        }
        Ok(())
      }
      Stage::Left if row.top == row.aside => {
        let repository = Repository::around(&self.git, row.project.as_ref()).await?;
        row.stage = Stage::Making;
        self.undo(Some(&repository), &row, CutOff::Before).await?;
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
        let repository = self.repository_of(&row).await?;
        let _door = self.door_if(repository.as_ref()).await;
        self.finish_removing(repository.as_ref(), &row).await.map(drop)
      }
      Stage::Wanted | Stage::Made | Stage::Removed => Ok(()),
    }
  }

  pub async fn forget_unused(&self) -> Result<(), WorktreeError> {
    Ok(self.store.write(table::forget_unused).await?)
  }

  pub async fn project_of(&self, folder: &str) -> Result<Option<String>, WorktreeError> {
    let folder = folder.to_owned();
    let of = move |look: &rusqlite::Connection| table::project_of(look, &folder);
    Ok(self.store.read(of).await?)
  }
}

/// Of this commit. Where a link leads to a share, each is a small file with its target in it, as where nobody has the right to make
/// one.
async fn checked_out_in(
  git: &Git,
  repository: &Repository,
  top: &Path,
  own: &Path,
  commit: &str,
) -> Result<Repository, GitError> {
  let mut worktree = repository.in_new_worktree(top, own);
  if has_link_to_a_share(git, repository, commit).await? {
    worktree
      .taken_away
      .push(("core.symlinks".to_owned(), "false".to_owned()));
  }
  Ok(worktree)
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

enum Name {
  OrNumbered(String),
  Only(String),
}

impl Name {
  fn first(&self) -> &str {
    let (Self::OrNumbered(name) | Self::Only(name)) = self;
    name
  }

  fn tried(&self) -> impl Iterator<Item = String> {
    let most = match self {
      Self::OrNumbered(_) => usize::MAX,
      Self::Only(_) => 1,
    };
    numbered(self.first()).take(most)
  }
}

struct Wanted {
  name: Name,
  commit: String,
  existing_branch: Option<String>,
}

struct Onward {
  commit: String,
  on_branch: bool,
}

#[derive(PartialEq, Eq)]
enum Maker {
  Us,
  Unknown,
  SomebodyElse,
}

#[derive(PartialEq, Eq)]
enum Commits {
  Elsewhere,
  OnlyThere,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CutOff {
  /// Nobody else can have been in it, and a file can be half written.
  JustNow,
  Before,
}

struct HalfMade {
  own: PathBuf,
  is_marked: bool,
}

struct Part {
  own: PathBuf,
  /// It need not be there.
  top: PathBuf,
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

/// A folder is another worktree if it has another mark, whatever its name.
fn other_than(top: &Path, mark: &str) -> Result<Option<Found>, GitError> {
  if folder::is_through_a_link(top) {
    return Ok(Some(Found::Replaced));
  }
  if top.symlink_metadata().is_err() {
    return Ok(Some(Found::Gone));
  }
  if !folder::is_itself(top) || !top.join(".git").symlink_metadata().is_ok_and(|git| git.is_file()) {
    return Ok(Some(Found::Replaced));
  }
  let Some(own) = own_of(top)? else {
    return Ok(Some(Found::Forgotten));
  };
  let is_ours = mark_in(&own)?.is_some_and(|there| there == mark);
  Ok((!is_ours).then_some(Found::Replaced))
}

/// It gets its mark only once git has made its part, so without one it is ours only as long as nothing is in it.
fn half_made(common: &Path, top: &Path, mark: &str) -> Result<Option<HalfMade>, GitError> {
  if folder::is_through_a_link(top) {
    return Ok(None);
  }
  let Some(own) = own_that_names(common, top) else {
    return Ok(None);
  };
  let has_git = top.join(".git").symlink_metadata().is_ok();
  if has_git && !own_of(top)?.is_some_and(|there| is_same(&there, &own)) {
    return Ok(None);
  }
  let there = mark_in(&own)?.filter(|there| !there.is_empty());
  let is_ours = match &there {
    Some(there) => there == mark,
    None => !own.join("index").exists() && holds_only_git(top)?,
  };
  Ok(is_ours.then_some(HalfMade {
    own,
    is_marked: there.is_some(),
  }))
}

fn holds_only_git(top: &Path) -> io::Result<bool> {
  let inside = match fs::read_dir(top) {
    Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(true),
    inside => inside?,
  };
  for found in inside {
    if found?.file_name() != ".git" {
      return Ok(false);
    }
  }
  Ok(true)
}

/// The mark can have become a link as well.
fn mark_in(own: &Path) -> Result<Option<String>, GitError> {
  let there = Workspace::open(own, &[], None)?.find(MARK).ok();
  Ok(there.and_then(|there| git_line(&there)))
}

/// It blocks. No server is asked: git's part of a worktree on a share is never found.
pub fn is_still(top: &Path, mark: &str) -> bool {
  !is_on_the_network(top) && matches!(other_than(top, mark), Ok(None))
}

/// `None` also if that belongs to another folder: whoever copies a worktree has two that name it.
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
  let mut all = parts(common).into_iter();
  all.find(|part| is_same(&part.top, top)).map(|part| part.own)
}

fn is_same(one: &Path, other: &Path) -> bool {
  small(one) == small(other)
}

fn small(path: &Path) -> PathBuf {
  path.to_string_lossy().to_lowercase().into()
}

fn parts(common: &Path) -> Vec<Part> {
  let all = fs::read_dir(common.join("worktrees")).into_iter().flatten();
  let all = all.filter_map(|own| Some(own.ok()?.path()));
  all
    .filter_map(|own| {
      let top = named_by(&own)?;
      Some(Part { own, top })
    })
    .collect()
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
