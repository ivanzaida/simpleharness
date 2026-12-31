use std::path::PathBuf;

use rusqlite::{Connection, Transaction, params};
use simpleharness_link::chat::ChatId;
use simpleharness_link::worktree::{Names, WorktreeId};
use tokio_util::sync::CancellationToken;

use super::name;
use super::repository::Repository;
use super::table::{self, Row, Stage, sql};
use super::{WorktreeError, Worktrees};

pub(crate) const TABLES: &str = "
  CREATE TABLE worktrees_of_chats (
    chat INTEGER NOT NULL REFERENCES chats ON DELETE CASCADE,
    worktree INTEGER NOT NULL REFERENCES worktrees ON DELETE CASCADE,
    PRIMARY KEY (chat, worktree)
  ) STRICT;
  CREATE INDEX chats_that_made_worktree ON worktrees_of_chats (worktree);
";

#[derive(Debug)]
pub struct MadeByChat {
  pub row: Row,
  /// Of the folder that it was made from, and so not in it.
  pub uncommitted: Names,
}

/// Where git has a branch that belongs to no worktree of ours.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckedOut {
  InTheRepository(PathBuf),
  InAWorktree(PathBuf),
}

/// `None` if the name can be used as it is, and otherwise the nearest one that can.
pub fn instead_of(name: &str) -> Option<String> {
  let allowed = name::of(name, 0);
  (allowed != name).then_some(allowed)
}

impl Worktrees {
  /// It begins at the commit that `folder` is at. If it fails or is given up, nothing of it is left.
  pub async fn make_for_chat(
    &self,
    chat: ChatId,
    project: &str,
    folder: &str,
    name: &str,
    given_up: &CancellationToken,
  ) -> Result<MadeByChat, WorktreeError> {
    let start = self.start(folder, None).await?;
    let uncommitted = self.uncommitted(&start).await?;
    let wanted = Row {
      project: project.into(),
      stage: Stage::Wanted,
      below: start.below,
      from_branch: start.branch,
      began: start.commit,
      ..Row::default()
    };
    let give = move |change: &Transaction| {
      let worktree = table::add(change, &wanted)?;
      change.execute(
        "INSERT INTO worktrees_of_chats (chat, worktree) VALUES (?, ?)",
        params![sql(chat), sql(worktree)],
      )?;
      Ok(worktree)
    };
    let id = self.store.write(give).await?;
    match self.make_exactly(id, name, given_up).await {
      Ok(row) => Ok(MadeByChat { row, uncommitted }),
      Err(error) => {
        self.store.write(move |change| table::forget(change, id)).await?;
        Err(error)
      }
    }
  }

  /// Also those that are removed, for they can be restored.
  pub async fn of_chat(&self, chat: ChatId) -> Result<Vec<Row>, WorktreeError> {
    let find = move |look: &Connection| table::of_chat(look, chat);
    Ok(self.store.read(find).await?)
  }

  pub async fn made_by_chats(&self, worktree: WorktreeId) -> Result<Vec<ChatId>, WorktreeError> {
    let find = move |look: &Connection| {
      let mut find = look.prepare("SELECT chat FROM worktrees_of_chats WHERE worktree = ? ORDER BY chat")?;
      let chats = find.query_map([sql(worktree)], |row| row.get::<_, i64>(0).map(i64::unsigned_abs))?;
      chats.collect()
    };
    Ok(self.store.read(find).await?)
  }

  pub async fn there(&self) -> Result<Vec<Row>, WorktreeError> {
    Ok(self.store.read(table::there).await?)
  }

  pub async fn checked_out(&self, folder: &str, branch: &str) -> Result<Option<CheckedOut>, WorktreeError> {
    let repository = Repository::around(&self.git, folder.as_ref()).await?;
    let listed = self
      .git
      .lines(&repository, &["worktree", "list", "--porcelain"])
      .await?;
    let branch = format!("branch refs/heads/{branch}");
    let mut tops = Vec::new();
    for line in listed {
      if let Some(top) = line.strip_prefix("worktree ") {
        tops.push(PathBuf::from_iter(PathBuf::from(top).components()));
      } else if line == branch {
        // Git names the folder of the repository itself first.
        let is_repository = tops.len() == 1;
        return Ok(tops.pop().map(|top| match is_repository {
          true => CheckedOut::InTheRepository(top),
          false => CheckedOut::InAWorktree(top),
        }));
      }
    }
    Ok(None)
  }

  /// Before anybody can make one: a crash can have come between the row and the first step.
  pub async fn forget_unmade(&self) -> Result<(), WorktreeError> {
    let forget = |change: &Transaction| {
      change.execute(
        "DELETE FROM worktrees WHERE stage = 'wanted' AND id IN (SELECT worktree FROM worktrees_of_chats)",
        [],
      )
    };
    self.store.write(forget).await?;
    Ok(())
  }
}

/// What was made in the chat stays with both, also if the new one begins before that.
pub(crate) fn copy(change: &Transaction, old: ChatId, new: ChatId) -> rusqlite::Result<()> {
  change.execute(
    "INSERT INTO worktrees_of_chats (chat, worktree) SELECT ?1, worktree FROM worktrees_of_chats WHERE chat = ?2",
    params![sql(new), sql(old)],
  )?;
  Ok(())
}
