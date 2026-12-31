use std::path::MAIN_SEPARATOR_STR;

use rusqlite::{Connection, OptionalExtension, Row as Columns, Transaction, params};
use simpleharness_link::chat::ChatId;
use simpleharness_link::worktree::{Beginning, Stage as Shown, Worktree, WorktreeId};

pub(crate) const TABLES: &str = "
  CREATE TABLE worktrees (
    -- Never given twice: a window may still know the number of one that is gone.
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project TEXT NOT NULL,
    -- wanted, making, made, removing, removed, or left: a folder that nobody works in any more and that only has to go.
    stage TEXT NOT NULL,
    top TEXT NOT NULL DEFAULT '',
    -- Empty if the project is all of its repository, else its folder there, with slashes.
    below TEXT NOT NULL DEFAULT '',
    branch TEXT NOT NULL DEFAULT '',
    -- Is in the log of the branch if we have made it, and goes with it when it is renamed. Empty for one that is not ours: that is
    -- never removed.
    branch_mark TEXT NOT NULL DEFAULT '',
    -- Where it began. Until it is made, the commit is what was asked for.
    from_branch TEXT,
    began TEXT NOT NULL,
    -- The commit that it is made at, or was at when somebody last looked. Empty until it was made once.
    last TEXT NOT NULL DEFAULT '',
    -- Is in a file in its part of .git too, for another program can make one of the same name.
    mark TEXT NOT NULL DEFAULT '',
    aside TEXT NOT NULL DEFAULT ''
  ) STRICT;

  ALTER TABLE chats ADD COLUMN worktree INTEGER REFERENCES worktrees;
  CREATE INDEX chats_of_worktree ON chats (worktree);
";

pub(crate) const COLUMNS: &str = "worktrees.id, worktrees.stage, worktrees.top, worktrees.below, worktrees.branch, \
                                  worktrees.from_branch, worktrees.began";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
  #[default]
  Wanted,
  Making,
  Made,
  Removing,
  Removed,
  Left,
}

impl Stage {
  const ALL: [(Self, &'static str); 6] = [
    (Self::Wanted, "wanted"),
    (Self::Making, "making"),
    (Self::Made, "made"),
    (Self::Removing, "removing"),
    (Self::Removed, "removed"),
    (Self::Left, "left"),
  ];

  fn name(self) -> &'static str {
    let named = Self::ALL.iter().find(|(stage, _)| *stage == self);
    named.map_or("wanted", |(_, name)| name)
  }

  /// What nobody knows is there, so that nothing is made or removed because of it.
  fn of(name: &str) -> Self {
    let named = Self::ALL.iter().find(|(_, known)| *known == name);
    named.map_or(Self::Made, |(stage, _)| *stage)
  }

  fn shown(self) -> Shown {
    match self {
      Self::Wanted => Shown::Wanted,
      Self::Making => Shown::Making,
      Self::Made => Shown::Made,
      Self::Removing | Self::Removed | Self::Left => Shown::Removed,
    }
  }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
  pub id: WorktreeId,
  pub project: String,
  pub stage: Stage,
  pub top: String,
  pub below: String,
  pub branch: String,
  pub branch_mark: String,
  pub from_branch: Option<String>,
  pub began: String,
  pub last: String,
  pub mark: String,
  pub aside: String,
}

impl Row {
  pub fn shown(&self) -> Worktree {
    shown(
      self.id,
      self.stage,
      &self.top,
      &self.below,
      &self.branch,
      self.from_branch.clone(),
      &self.began,
    )
  }

  pub fn unseen(&self) -> String {
    format!("unseen-{}", self.mark)
  }
}

fn shown(
  id: WorktreeId,
  stage: Stage,
  top: &str,
  below: &str,
  branch: &str,
  from_branch: Option<String>,
  began: &str,
) -> Worktree {
  Worktree {
    id,
    stage: stage.shown(),
    folder: match below {
      "" => top.into(),
      below => [top, &below.replace('/', MAIN_SEPARATOR_STR)].join(MAIN_SEPARATOR_STR),
    },
    branch: branch.into(),
    from: Beginning {
      branch: from_branch,
      commit: began.into(),
    },
  }
}

pub(crate) fn listed(row: &Columns, first: usize) -> rusqlite::Result<Option<Worktree>> {
  let Some(id) = row.get::<_, Option<i64>>(first)? else {
    return Ok(None);
  };
  let text = |column: usize| row.get_ref(first + column)?.as_str().map_err(rusqlite::Error::from);
  Ok(Some(shown(
    id.unsigned_abs(),
    Stage::of(text(1)?),
    text(2)?,
    text(3)?,
    text(4)?,
    row.get(first + 5)?,
    text(6)?,
  )))
}

const ALL: &str = "SELECT id, project, stage, top, below, branch, from_branch, began, last, mark, aside, branch_mark
                   FROM worktrees";

fn row(row: &Columns) -> rusqlite::Result<Row> {
  Ok(Row {
    id: row.get::<_, i64>(0)?.unsigned_abs(),
    project: row.get(1)?,
    stage: Stage::of(row.get_ref(2)?.as_str()?),
    top: row.get(3)?,
    below: row.get(4)?,
    branch: row.get(5)?,
    from_branch: row.get(6)?,
    began: row.get(7)?,
    last: row.get(8)?,
    mark: row.get(9)?,
    aside: row.get(10)?,
    branch_mark: row.get(11)?,
  })
}

pub fn find(look: &Connection, id: WorktreeId) -> rusqlite::Result<Option<Row>> {
  look
    .query_row(&format!("{ALL} WHERE id = ?"), [sql(id)], row)
    .optional()
}

pub fn unfinished(look: &Connection) -> rusqlite::Result<Vec<Row>> {
  let mut find = look.prepare(&format!("{ALL} WHERE stage IN ('making', 'removing', 'left')"))?;
  find.query_map([], row)?.collect()
}

pub fn chats(look: &Connection, id: WorktreeId) -> rusqlite::Result<Vec<ChatId>> {
  let find = "SELECT id FROM chats WHERE worktree = ?1
              UNION SELECT chat FROM worktrees_of_helpers WHERE worktree = ?1
              UNION SELECT chat FROM worktrees_of_chats WHERE worktree = ?1 ORDER BY 1";
  let mut find = look.prepare(find)?;
  let chats = find.query_map([sql(id)], |row| row.get::<_, i64>(0).map(i64::unsigned_abs))?;
  chats.collect()
}

pub fn of_chat(look: &Connection, chat: ChatId) -> rusqlite::Result<Vec<Row>> {
  let mut find = look.prepare(&format!(
    "{ALL} WHERE id IN (SELECT worktree FROM worktrees_of_chats WHERE chat = ?) ORDER BY id"
  ))?;
  find.query_map([sql(chat)], row)?.collect()
}

/// The newest first.
pub fn there(look: &Connection) -> rusqlite::Result<Vec<Row>> {
  let mut find = look.prepare(&format!("{ALL} WHERE stage IN ('making', 'made') ORDER BY id DESC"))?;
  find.query_map([], row)?.collect()
}

pub fn project_of(look: &Connection, folder: &str) -> rusqlite::Result<Option<String>> {
  let mut find = look.prepare(&format!("{ALL} WHERE stage = 'made'"))?;
  let mut made = find.query_map([], row)?;
  let found = made.find(|row| row.as_ref().is_ok_and(|row| row.shown().folder == folder));
  Ok(found.transpose()?.map(|row| row.project))
}

pub(crate) fn add(change: &Transaction, new: &Row) -> rusqlite::Result<WorktreeId> {
  let add =
    "INSERT INTO worktrees (project, stage, top, below, branch, from_branch, began, last, mark, aside, branch_mark)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)";
  change.execute(
    add,
    params![
      new.project,
      new.stage.name(),
      new.top,
      new.below,
      new.branch,
      new.from_branch,
      new.began,
      new.last,
      new.mark,
      new.aside,
      new.branch_mark
    ],
  )?;
  Ok(change.last_insert_rowid() as u64)
}

pub fn save(change: &Transaction, new: &Row) -> rusqlite::Result<()> {
  let save = "UPDATE worktrees SET stage = ?, top = ?, below = ?, branch = ?, from_branch = ?, began = ?, last = ?,
              mark = ?, aside = ?, branch_mark = ? WHERE id = ?";
  change.execute(
    save,
    params![
      new.stage.name(),
      new.top,
      new.below,
      new.branch,
      new.from_branch,
      new.began,
      new.last,
      new.mark,
      new.aside,
      new.branch_mark,
      sql(new.id)
    ],
  )?;
  Ok(())
}

/// The rest may be another one by now, for whoever only looks holds nobody up.
pub fn remember(change: &Transaction, new: &Row) -> rusqlite::Result<()> {
  let remember = "UPDATE worktrees SET branch = ?, branch_mark = ?, last = ? WHERE id = ? AND mark = ?";
  change.execute(
    remember,
    params![new.branch, new.branch_mark, new.last, sql(new.id), new.mark],
  )?;
  Ok(())
}

pub fn forget(change: &Transaction, id: WorktreeId) -> rusqlite::Result<()> {
  change.execute("DELETE FROM worktrees WHERE id = ?", [sql(id)])?;
  Ok(())
}

pub fn forget_unused(change: &Transaction) -> rusqlite::Result<()> {
  change.execute(
    "DELETE FROM worktrees WHERE stage IN ('wanted', 'removed')
     AND id NOT IN (SELECT worktree FROM chats WHERE worktree IS NOT NULL)
     AND id NOT IN (SELECT worktree FROM worktrees_of_helpers)
     AND id NOT IN (SELECT worktree FROM worktrees_of_chats)",
    [],
  )?;
  Ok(())
}

pub(super) fn sql(id: WorktreeId) -> i64 {
  i64::try_from(id).unwrap_or(i64::MAX)
}
