//! A helper can have a worktree of its own. It belongs to the chat as well, and goes with that.

use std::time::Duration;

use rusqlite::{Connection, Transaction, params};
use simpleharness_link::chat::ChatId;
use simpleharness_link::helper::Left;
use simpleharness_link::worktree::{Names, Worktree, WorktreeId};
use tokio::time::timeout;

use super::repository::Repository;
use super::table::{self, Row, Stage, sql};
use super::{Found, WorktreeError, Worktrees, look};

pub(crate) const TABLES: &str = "
  CREATE TABLE worktrees_of_helpers (
    chat INTEGER NOT NULL REFERENCES chats ON DELETE CASCADE,
    worktree INTEGER NOT NULL REFERENCES worktrees,
    -- NULL once somebody has gone back to before this helper, for its number is given again.
    helper INTEGER,
    PRIMARY KEY (chat, worktree)
  ) STRICT;
  CREATE INDEX chats_of_worktree_of_helper ON worktrees_of_helpers (worktree);
";

const MOST_COMMITS: &str = "--max-count=10";
const LONGEST_COMMIT: usize = 100;
const MOST_FILES: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OfHelper {
  pub chat: ChatId,
  pub helper: Option<u32>,
  pub worktree: WorktreeId,
}

impl Worktrees {
  /// It begins at the commit that `folder` is at, and lies in the project all the same: one within another could not be removed
  /// without it.
  pub async fn wanted_beside(&self, project: &str, folder: &str) -> Result<Row, WorktreeError> {
    let start = self.start(folder, None).await?;
    Ok(Row {
      project: project.into(),
      stage: Stage::Wanted,
      below: start.below,
      from_branch: start.branch,
      began: start.commit,
      ..Row::default()
    })
  }

  pub async fn give_to_helper(&self, chat: ChatId, helper: u32, wanted: Row) -> Result<WorktreeId, WorktreeError> {
    let give = move |change: &Transaction| {
      let worktree = table::add(change, &wanted)?;
      change.execute(
        "INSERT INTO worktrees_of_helpers (chat, worktree, helper) VALUES (?, ?, ?)",
        params![sql(chat), sql(worktree), helper],
      )?;
      Ok(worktree)
    };
    Ok(self.store.write(give).await?)
  }

  pub async fn of_helpers(&self, chat: ChatId) -> Result<Vec<OfHelper>, WorktreeError> {
    Ok(self.store.read(move |look| find(look, "chat", chat)).await?)
  }

  pub async fn helpers_with(&self, worktree: WorktreeId) -> Result<Vec<OfHelper>, WorktreeError> {
    Ok(self.store.read(move |look| find(look, "worktree", worktree)).await?)
  }

  /// Whoever waits for the helper has to hear at least where its work is.
  pub async fn left_within(&self, id: WorktreeId, patience: Duration) -> Option<Left> {
    let looked = timeout(patience, self.left(id)).await;
    let why = match looked {
      Ok(Ok(left)) => return left,
      Ok(Err(error)) => error.to_string(),
      Err(_) => "git takes too long".into(),
    };
    tracing::warn!(
      why,
      worktree = id,
      "nobody knows what a helper has left in its worktree"
    );
    let row = self.row(id).await.ok().filter(|row| row.stage == Stage::Made)?;
    let Worktree { folder, branch, .. } = row.shown();
    Some(Left {
      worktree: id,
      folder,
      branch: Some(branch),
      is_unknown: true,
      commits: Names::default(),
      unmerged: 0,
      lines: None,
      uncommitted: Names::default(),
    })
  }

  /// `None` if it was never made, or is gone.
  pub async fn left(&self, id: WorktreeId) -> Result<Option<Left>, WorktreeError> {
    let row = self.row(id).await?;
    if row.stage != Stage::Made {
      return Ok(None);
    }
    let Found::Here(repository) = self.found(&row).await? else {
      return Ok(None);
    };
    let (contents, why) = look::contents(&self.git, &repository, &row).await?;
    self.remember(&repository, &row, &contents).await?;
    let first = match contents.commits {
      0 => Vec::new(),
      _ => self.newest_commits(&repository, &row).await?,
    };
    let mut uncommitted = contents.uncommitted;
    uncommitted.first.truncate(MOST_FILES);
    Ok(Some(Left {
      worktree: id,
      folder: row.shown().folder,
      branch: contents.branch,
      is_unknown: why.is_some(),
      commits: Names {
        count: contents.commits,
        first,
      },
      unmerged: contents.unmerged,
      lines: contents.lines,
      uncommitted,
    }))
  }

  async fn newest_commits(&self, repository: &Repository, row: &Row) -> Result<Vec<String>, WorktreeError> {
    let since = format!("{}..HEAD", row.began);
    // Without a look at who has signed them: the settings of a repository can name a program for that.
    let arguments = [
      "log",
      MOST_COMMITS,
      "--format=%h %s",
      "--no-show-signature",
      "--no-mailmap",
      "--no-notes",
      &since,
      "--",
    ];
    let commits = self.git.lines(repository, &arguments).await?;
    let short = |commit: String| match commit.char_indices().nth(LONGEST_COMMIT) {
      Some((end, _)) => format!("{}…", &commit[..end]),
      None => commit,
    };
    Ok(commits.into_iter().map(short).collect())
  }

  pub async fn is_to_be_made(&self, id: WorktreeId) -> Result<bool, WorktreeError> {
    Ok(matches!(self.row(id).await?.stage, Stage::Wanted | Stage::Making))
  }

  /// What would be lost with it is that of which the person was told, so that of several all go or none.
  pub async fn can_go(&self, id: WorktreeId, seen: &str) -> Result<(), WorktreeError> {
    let row = self.row(id).await?;
    if row.stage != Stage::Made {
      return Ok(());
    }
    let is_there = match self.found(&row).await? {
      Found::Here(repository) => look::contents(&self.git, &repository, &row).await?.0.seen,
      Found::Forgotten => match self.unseen(&row).await? {
        Some(unseen) => unseen,
        None => return Err(WorktreeError::Forgotten { folder: row.top }),
      },
      Found::Unknown(error) => return Err(error.into()),
      Found::Gone | Found::Replaced => return Ok(()),
    };
    match is_there == seen {
      true => Ok(()),
      false => Err(WorktreeError::ChangedSince),
    }
  }
}

fn find(look: &Connection, by: &str, id: u64) -> rusqlite::Result<Vec<OfHelper>> {
  let find = format!("SELECT chat, helper, worktree FROM worktrees_of_helpers WHERE {by} = ? ORDER BY worktree, chat");
  let mut find = look.prepare(&find)?;
  let found = find.query_map([sql(id)], |row| {
    Ok(OfHelper {
      chat: row.get::<_, i64>(0)?.unsigned_abs(),
      helper: row.get(1)?,
      worktree: row.get::<_, i64>(2)?.unsigned_abs(),
    })
  })?;
  found.collect()
}

/// Both go on in the same one, as two chats that begin from each other do.
pub(crate) fn copy(change: &Transaction, old: ChatId, new: ChatId, helpers: &str) -> rusqlite::Result<()> {
  change.execute(
    "INSERT INTO worktrees_of_helpers (chat, worktree, helper)
     SELECT ?1, worktree, helper FROM worktrees_of_helpers
     WHERE chat = ?2 AND helper IN (SELECT value FROM json_each(?3))",
    params![sql(new), sql(old), helpers],
  )?;
  Ok(())
}

/// The worktree stays with its chat, for something can be in it that is nowhere else.
pub(crate) fn forget_helpers(change: &Transaction, chat: ChatId, helpers: &str) -> rusqlite::Result<()> {
  change.execute(
    "UPDATE worktrees_of_helpers SET helper = NULL
     WHERE chat = ? AND helper IN (SELECT value FROM json_each(?))",
    params![sql(chat), helpers],
  )?;
  Ok(())
}
