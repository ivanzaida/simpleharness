use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use rusqlite::Connection;
use simpleharness_link::chat::ChatId;
use simpleharness_link::worktree::{Found as Listed, InProject, MadeWithGit, Obstacle, Stand, WorktreeId};
use tokio::time::timeout;

use super::folder::is_through_a_link;
use super::git::GitError;
use super::repository::{Repository, blocking};
use super::table::{self, Row, Stage};
use super::{Found, WorktreeError, Worktrees, is_same, look, mark_in, other_than, own_of, own_that_names, small};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Owner {
  pub chat: ChatId,
  pub helper: Option<u32>,
}

struct Part {
  made: MadeWithGit,
  mark: Option<String>,
  since: Option<SystemTime>,
}

impl Worktrees {
  pub async fn owners(&self) -> Result<BTreeMap<WorktreeId, Owner>, WorktreeError> {
    Ok(self.store.read(owners).await?)
  }

  /// `projects` are the folders of all of them: one that is a worktree itself is no line in the list of another one.
  pub async fn in_project(
    &self,
    project: &str,
    projects: Vec<String>,
    patience: Duration,
  ) -> Result<InProject, WorktreeError> {
    let (there, unfinished) = self
      .store
      .read(|look| Ok((table::there(look)?, table::unfinished(look)?)))
      .await?;
    let own: Vec<_> = there.iter().filter(|row| row.project == project).cloned().collect();
    let all: Vec<_> = there.into_iter().chain(unfinished).collect();
    let (lost, made_with_git) = tokio::join!(
      timeout(patience, lost(own.clone())),
      timeout(patience, self.made_with_git(project)),
    );
    let lost = lost.ok().and_then(Result::ok);
    let lost = lost.unwrap_or_else(|| own.iter().map(|_| (false, None)).collect());
    let (parts, why_not_all) = match made_with_git {
      Ok(Ok(parts)) => (parts, None),
      Ok(Err(error)) => (Vec::new(), Some(error.into())),
      Err(_) => (Vec::new(), Some(Obstacle::DoesNotAnswer)),
    };
    let is_project = |top: &Path| {
      projects
        .iter()
        .any(|project| small(project.as_ref()).starts_with(small(top)))
    };
    let parts = parts.into_iter().filter(|part| {
      let top = Path::new(&part.made.folder);
      !is_project(top) && !all.iter().any(|row| is_of(row, top, part.mark.as_deref()))
    });
    let mut parts = parts.peekable();
    let mut in_order = Vec::new();
    for (row, (is_lost, since)) in own.iter().zip(lost) {
      while let Some(part) = parts.next_if(|part| since.is_some() && part.since > since) {
        in_order.push(Listed::MadeWithGit(part.made));
      }
      in_order.push(Listed::Kept {
        worktree: row.id,
        is_lost,
      });
    }
    in_order.extend(parts.map(|part| Listed::MadeWithGit(part.made)));
    Ok(InProject {
      all: in_order,
      why_not_all,
    })
  }

  async fn made_with_git(&self, project: &str) -> Result<Vec<Part>, GitError> {
    let repository = Repository::around(&self.git, project.as_ref()).await?;
    let listed = self
      .git
      .lines(&repository, &["worktree", "list", "--porcelain"])
      .await?;
    let mut all: Vec<MadeWithGit> = Vec::new();
    for line in &listed {
      if let Some(top) = line.strip_prefix("worktree ") {
        all.push(MadeWithGit {
          // Git writes it with slashes, also on Windows.
          folder: PathBuf::from_iter(Path::new(top).components())
            .to_string_lossy()
            .into_owned(),
          branch: None,
          commit: String::new(),
        });
      } else if let Some(last) = all.last_mut() {
        if let Some(commit) = line.strip_prefix("HEAD ") {
          commit.clone_into(&mut last.commit);
        } else if let Some(branch) = line.strip_prefix("branch refs/heads/") {
          last.branch = Some(branch.to_owned());
        }
      }
    }
    blocking(move || {
      // Git names the folder of the repository itself first.
      let beside = all.into_iter().skip(1);
      let beside = beside.filter(|made| !is_same(made.folder.as_ref(), &repository.top));
      let mut parts: Vec<_> = beside
        .map(|made| {
          let own = own_that_names(&repository.common, made.folder.as_ref());
          Part {
            mark: own.as_deref().and_then(|own| mark_in(own).ok().flatten()),
            since: own.as_deref().and_then(since),
            made,
          }
        })
        .collect();
      parts.sort_by_key(|part| std::cmp::Reverse(part.since));
      Ok(parts)
    })
    .await
  }

  pub async fn stand_within(&self, row: &Row, patience: Duration) -> Result<Stand, WorktreeError> {
    let stand = timeout(patience, self.stand(row)).await;
    stand.unwrap_or(Ok(Stand::Unknown(Obstacle::DoesNotAnswer)))
  }

  pub async fn stand_of_made_with_git(
    &self,
    project: &str,
    folder: &str,
    patience: Duration,
  ) -> Result<Stand, WorktreeError> {
    let looked = timeout(patience, self.contents_of_made_with_git(project, folder.into())).await;
    Ok(match looked {
      Ok(Ok(stand)) => stand,
      Ok(Err(error)) => Stand::Unknown(error.into()),
      Err(_) => Stand::Unknown(Obstacle::DoesNotAnswer),
    })
  }

  async fn contents_of_made_with_git(&self, project: &str, top: PathBuf) -> Result<Stand, GitError> {
    let around = Repository::around(&self.git, project.as_ref()).await?;
    let (common, folder) = (around.common.clone(), top.clone());
    // Only what belongs to the repository of the project is looked into, whatever lies in the folder by now.
    let found = blocking(move || {
      Ok(match own_that_names(&common, &folder) {
        Some(_) if folder.symlink_metadata().is_err() => Some(Stand::Gone),
        None => Some(Stand::Gone),
        Some(own) if own_of(&folder)?.is_some_and(|there| is_same(&there, &own)) => None,
        Some(_) => Some(Stand::Replaced),
      })
    });
    if let Some(stand) = found.await? {
      return Ok(stand);
    }
    let repository = Repository::at(&self.git, &top).await?;
    let git = &self.git;
    let branch = git.branch(&repository).await?;
    let mut began = match &branch {
      Some(branch) => {
        let branch = format!("refs/heads/{branch}");
        let log = ["log", "-g", "--no-show-signature", "--format=%H", &branch, "--"];
        git.lines(&repository, &log).await?.pop()
      }
      None => None,
    };
    if began.is_none() {
      began = git.commit(&repository, "HEAD").await?;
    }
    let row = Row {
      stage: Stage::Made,
      branch: branch.unwrap_or_default(),
      began: began.unwrap_or_default(),
      ..Row::default()
    };
    let (contents, why) = look::contents(git, &repository, &row).await?;
    Ok(match why {
      None => Stand::There(contents),
      Some(why) => Stand::Unknown(why.into()),
    })
  }
}

fn is_of(row: &Row, top: &Path, mark: Option<&str>) -> bool {
  // While one is made or removed its mark is not there yet, or no longer.
  let can_be_without = matches!(row.stage, Stage::Making | Stage::Removing);
  is_same(row.top.as_ref(), top) && (can_be_without || mark == Some(&*row.mark))
}

async fn lost(rows: Vec<Row>) -> Result<Vec<(bool, Option<SystemTime>)>, GitError> {
  blocking(move || {
    let look = |row: &Row| {
      let top = Path::new(&row.top);
      let is_lost = row.stage == Stage::Made
        && matches!(
          other_than(top, &row.mark),
          Ok(Some(Found::Gone | Found::Replaced | Found::Forgotten))
        );
      let own = (!is_lost).then(|| own_of(top).ok().flatten()).flatten();
      (is_lost, own.as_deref().and_then(since))
    };
    Ok(rows.iter().map(look).collect())
  })
  .await
}

/// Git writes this file when it makes the worktree, and never again. By now it can be a link to a share, which nobody may follow.
fn since(own: &Path) -> Option<SystemTime> {
  let file = own.join("commondir");
  if is_through_a_link(&file) {
    return None;
  }
  fs::symlink_metadata(file).ok()?.modified().ok()
}

fn owners(look: &Connection) -> rusqlite::Result<BTreeMap<WorktreeId, Owner>> {
  let mut find = look.prepare(
    "SELECT worktree, id, NULL, 0 AS nearness FROM chats WHERE worktree IS NOT NULL
     UNION ALL SELECT worktree, chat, helper, 1 FROM worktrees_of_helpers
     UNION ALL SELECT worktree, chat, NULL, 1 FROM worktrees_of_chats
     ORDER BY nearness, 2",
  )?;
  let found = find.query_map([], |row| {
    let owner = Owner {
      chat: row.get::<_, i64>(1)?.unsigned_abs(),
      helper: row.get(2)?,
    };
    Ok((row.get::<_, i64>(0)?.unsigned_abs(), owner))
  })?;
  let mut owners = BTreeMap::new();
  for found in found {
    let (worktree, owner) = found?;
    owners.entry(worktree).or_insert(owner);
  }
  Ok(owners)
}
