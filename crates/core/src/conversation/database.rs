//! The chats in the database.
//!
//! An entry is saved as JSON, in the form in which a window gets it. One that cannot be read is of a kind that a newer
//! version has added, and is left out.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension, Row, ToSql, Transaction, params};
use serde::Serialize;
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, Entry, Listed, Now, Picture, What};
use simpleharness_link::turn::{Ended, Helped, HelperNews};

use super::changes::notes::{Left, Note, Settled};
use super::changes::{Files, Texts};
use super::pieces;
use crate::tools::Image;
use crate::tools::change::Meant;

pub(crate) const TABLES: &str = "
  CREATE TABLE chats (
    -- Never given twice: a window may still know the number of a deleted chat.
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project TEXT NOT NULL,
    title TEXT NOT NULL,
    begun INTEGER NOT NULL,
    changed INTEGER NOT NULL,
    put_away INTEGER NOT NULL DEFAULT 0,
    -- How much an agent may do without asking: read, write or autopilot.
    mode TEXT NOT NULL,
    -- The first entry of what is not over yet, a turn or the work of a helper.
    open INTEGER
  ) STRICT;
  CREATE INDEX chats_of_project ON chats (project);

  CREATE TABLE chat_entries (
    chat INTEGER NOT NULL REFERENCES chats ON DELETE CASCADE,
    number INTEGER NOT NULL,
    entry TEXT NOT NULL,
    PRIMARY KEY (chat, number)
  ) STRICT;

  CREATE TABLE chat_pictures (
    chat INTEGER NOT NULL REFERENCES chats ON DELETE CASCADE,
    name TEXT NOT NULL,
    media_type TEXT NOT NULL,
    bytes BLOB NOT NULL,
    PRIMARY KEY (chat, name)
  ) STRICT;

  -- The files that are not as they were before an agent changed them, as JSON.
  CREATE TABLE chat_files (
    chat INTEGER PRIMARY KEY REFERENCES chats ON DELETE CASCADE,
    files TEXT NOT NULL
  ) STRICT;

  -- What these files were and what they are, by the hash of the text.
  CREATE TABLE chat_texts (
    chat INTEGER NOT NULL REFERENCES chats ON DELETE CASCADE,
    hash TEXT NOT NULL,
    text TEXT NOT NULL,
    PRIMARY KEY (chat, hash)
  ) STRICT;

  -- What a call is about to do to files. It goes when the chat has what the call did, so whatever is here when a runner
  -- begins was left by a crash.
  CREATE TABLE chat_notes (
    -- Of two notes the later one has the greater number.
    id INTEGER PRIMARY KEY,
    chat INTEGER NOT NULL REFERENCES chats ON DELETE CASCADE,
    -- Both are JSON: who is about to do what, and the texts before and after by their hashes.
    note TEXT NOT NULL,
    texts TEXT NOT NULL
  ) STRICT;

  -- What an agent has of the chat in a conversation of its own.
  CREATE TABLE chat_sessions (
    chat INTEGER NOT NULL REFERENCES chats ON DELETE CASCADE,
    agent TEXT NOT NULL,
    account TEXT NOT NULL,
    -- NULL if the agent no longer has it.
    session TEXT,
    -- The entry with which its last turn began. It knows everything up to the end of that turn. If it is gone, the turn in
    -- which that turned out.
    turn INTEGER NOT NULL,
    PRIMARY KEY (chat, agent, account)
  ) STRICT;

  -- How often a runner has begun with these chats.
  CREATE TABLE chat_starts (count INTEGER NOT NULL) STRICT;
  INSERT INTO chat_starts VALUES (0);
";

/// So many numbers each start of the runner has for itself. A window may have seen entries that were lost in a crash, and
/// their numbers must not come again with something else. The last saved one does not tell how far they went, and there can
/// be several crashes before anything is saved. No chat gets 4 GB between two starts.
const NUMBERS: u64 = 1 << 32;
/// How much of a chat is read at once, in bytes.
const MOST_AT_ONCE: usize = 1024 * 1024;

/// SQLite has no `u64`. No number here comes near the difference, except one that a window makes up.
fn sql(number: u64) -> i64 {
  i64::try_from(number).unwrap_or(i64::MAX)
}

/// The other way round. We never write one below zero.
fn number(row: &Row, column: usize) -> rusqlite::Result<u64> {
  row.get(column).map(i64::unsigned_abs)
}

/// The conversation of an account's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Session {
  pub agent: String,
  pub account: String,
  /// `None` if the agent no longer has it.
  pub name: Option<String>,
  /// It was last part of this one, or was found to be gone in it.
  pub turn: u64,
}

/// What is saved at once.
pub(super) struct Batch {
  pub chat: ChatId,
  pub entries: Vec<Entry>,
  pub pictures: Vec<(Picture, Image)>,
  pub session: Option<Session>,
  /// The first entry of what is not over after these.
  pub open: Option<u64>,
  /// The changed files, if one of these entries has changed some.
  pub files: Option<Arc<Files>>,
  /// What they need and the database may not have yet.
  pub texts: Texts,
  /// The notes of calls that are over: what they did is among these entries, or they did nothing.
  pub over: Vec<u64>,
}

pub(super) fn begin(change: &Transaction, project: &str, mode: Mode, now: u64) -> rusqlite::Result<ChatId> {
  let begin = "INSERT INTO chats (project, title, begun, changed, mode) VALUES (?1, '', ?2, ?2, ?3)";
  change.execute(begin, params![project, sql(now), name(mode)])?;
  Ok(change.last_insert_rowid() as u64)
}

fn name(mode: Mode) -> &'static str {
  match mode {
    Mode::Read => "read",
    Mode::Write => "write",
    Mode::Autopilot => "autopilot",
  }
}

const LISTED: &str = "SELECT id, project, title, begun, changed, put_away, mode FROM chats";

fn as_listed(row: &Row) -> rusqlite::Result<Listed> {
  Ok(Listed {
    id: number(row, 0)?,
    project: row.get(1)?,
    title: row.get(2)?,
    begun: number(row, 3)?,
    changed: number(row, 4)?,
    put_away: row.get(5)?,
    mode: match row.get_ref(6)?.as_str()? {
      "autopilot" => Mode::Autopilot,
      "write" => Mode::Write,
      // Also for anything that we did not write there: it must not allow more than it says.
      _ => Mode::Read,
    },
    // The database does not know this.
    now: Now::Idle,
  })
}

/// The chats of this project or of all, the one used last first.
pub(super) fn list(look: &Connection, project: Option<&str>) -> rusqlite::Result<Vec<Listed>> {
  let wanted = match project {
    Some(_) => "project = ?1",
    None => "?1 IS NULL",
  };
  let mut find = look.prepare_cached(&format!("{LISTED} WHERE {wanted} ORDER BY changed DESC, id DESC"))?;
  find.query_map([project], as_listed)?.collect()
}

pub(super) fn listed(look: &Connection, chat: ChatId) -> rusqlite::Result<Option<Listed>> {
  let mut find = look.prepare_cached(&format!("{LISTED} WHERE id = ?"))?;
  find.query_row([sql(chat)], as_listed).optional()
}

pub(super) fn rename(change: &Transaction, chat: ChatId, title: &str) -> rusqlite::Result<Option<ChatId>> {
  set(change, chat, "title", title)
}

pub(super) fn put_away(change: &Transaction, chat: ChatId, away: bool) -> rusqlite::Result<Option<ChatId>> {
  set(change, chat, "put_away", away)
}

pub(super) fn set_mode(change: &Transaction, chat: ChatId, mode: Mode) -> rusqlite::Result<Option<ChatId>> {
  set(change, chat, "mode", name(mode))
}

/// Gives the number of the chat, if there is one. So does the next one.
fn set(change: &Transaction, chat: ChatId, column: &str, value: impl ToSql) -> rusqlite::Result<Option<ChatId>> {
  let set = format!("UPDATE chats SET {column} = ? WHERE id = ?");
  let changed = change.execute(&set, params![value, sql(chat)])?;
  Ok((changed > 0).then_some(chat))
}

pub(super) fn delete(change: &Transaction, chat: ChatId) -> rusqlite::Result<Option<ChatId>> {
  let deleted = change.execute("DELETE FROM chats WHERE id = ?", [sql(chat)])?;
  Ok((deleted > 0).then_some(chat))
}

pub(super) fn save(change: &Transaction, batch: &Batch) -> rusqlite::Result<()> {
  let chat = sql(batch.chat);
  for (picture, image) in &batch.pictures {
    let mut add = change.prepare_cached("INSERT OR IGNORE INTO chat_pictures VALUES (?, ?, ?, ?)")?;
    add.execute(params![chat, picture.name, picture.media_type, &*image.bytes])?;
  }
  for entry in &batch.entries {
    insert(change, batch.chat, entry)?;
    if let What::Said(text) = &entry.what {
      let name = "UPDATE chats SET title = ? WHERE id = ? AND title = ''";
      change.execute(name, params![title(text), chat])?;
    }
  }
  if let Some(last) = batch.entries.last() {
    let mut touch = change.prepare_cached("UPDATE chats SET changed = ?, open = ? WHERE id = ?")?;
    touch.execute(params![sql(last.at), batch.open.map(sql), chat])?;
  }
  if let Some(files) = &batch.files {
    save_files(change, chat, files, &batch.texts)?;
  }
  for note in &batch.over {
    let mut remove = change.prepare_cached("DELETE FROM chat_notes WHERE id = ?")?;
    remove.execute([sql(*note)])?;
  }
  if let Some(session) = &batch.session {
    change.execute(
      "INSERT OR REPLACE INTO chat_sessions VALUES (?, ?, ?, ?, ?)",
      params![chat, session.agent, session.account, session.name, sql(session.turn)],
    )?;
  }
  Ok(())
}

/// Also removes the texts that none of the files has any more.
fn save_files(change: &Transaction, chat: i64, files: &Files, texts: &Texts) -> rusqlite::Result<()> {
  change.execute(
    "INSERT OR REPLACE INTO chat_files VALUES (?, ?)",
    params![chat, json(files)?],
  )?;
  let kept: BTreeSet<_> = files.kept().collect();
  for hash in &kept {
    if let Some(text) = texts.get(*hash) {
      let mut add = change.prepare_cached("INSERT OR IGNORE INTO chat_texts VALUES (?, ?, ?)")?;
      add.execute(params![chat, hash, &**text])?;
    }
  }
  change.execute(
    "DELETE FROM chat_texts WHERE chat = ? AND hash NOT IN (SELECT value FROM json_each(?))",
    params![chat, json(&kept)?],
  )?;
  Ok(())
}

/// Gives the number of the note.
pub(super) fn add_note(change: &Transaction, chat: ChatId, note: &Note, what: &Meant) -> rusqlite::Result<u64> {
  let mut add = change.prepare_cached("INSERT INTO chat_notes (chat, note, texts) VALUES (?, ?, ?)")?;
  add.execute(params![sql(chat), json(note)?, json(&note.texts(what))?])?;
  Ok(change.last_insert_rowid() as u64)
}

/// All notes, for the runner that has just begun.
pub(super) fn left(look: &Connection) -> rusqlite::Result<Vec<Left>> {
  let mut find = look.prepare("SELECT chat, note, texts FROM chat_notes ORDER BY chat, id")?;
  let mut rows = find.query([])?;
  let mut all: Vec<Left> = Vec::new();
  while let Some(row) = rows.next()? {
    let chat = number(row, 0)?;
    let note = serde_json::from_str(row.get_ref(1)?.as_str()?);
    let texts = serde_json::from_str::<HashMap<String, String>>(row.get_ref(2)?.as_str()?);
    let (note, texts) = match (note, texts) {
      (Ok(note), Ok(texts)) => (note, texts),
      (Err(error), _) | (_, Err(error)) => {
        tracing::error!(%error, chat, "what a crash has left in a chat cannot be read");
        continue;
      }
    };
    if all.last().is_none_or(|last| last.chat != chat) {
      all.push(Left {
        chat,
        files: files(look, chat)?,
        notes: Vec::new(),
        texts: Texts::new(),
      });
    }
    if let Some(left) = all.last_mut() {
      left.notes.push(note);
      left
        .texts
        .extend(texts.into_iter().map(|(hash, text)| (hash, text.into())));
    }
  }
  Ok(all)
}

fn json(value: &impl Serialize) -> rusqlite::Result<String> {
  serde_json::to_string(value).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))
}

fn insert(change: &Transaction, chat: ChatId, entry: &Entry) -> rusqlite::Result<()> {
  let text = json(entry)?;
  let mut add = change.prepare_cached("INSERT INTO chat_entries VALUES (?, ?, ?)")?;
  add.execute(params![sql(chat), sql(entry.number), text])?;
  Ok(())
}

/// The first line of the first message, short enough for a list.
fn title(message: &str) -> String {
  const LONGEST: usize = 60;
  let line = message.lines().map(str::trim).find(|line| !line.is_empty());
  let line = line.unwrap_or_default();
  let Some((end, _)) = line.char_indices().nth(LONGEST) else {
    return line.into();
  };
  let cut = &line[..end];
  let words = cut.rfind(char::is_whitespace).map_or(cut, |space| &cut[..space]);
  format!("{}…", words.trim_end())
}

/// Gives the entries after this number to `visit`, in order, until it says that it has enough. One that this version does
/// not know comes as `None`.
fn walk(
  look: &Connection,
  chat: ChatId,
  after: u64,
  mut visit: impl FnMut(u64, usize, Option<Entry>) -> bool,
) -> rusqlite::Result<()> {
  let mut find =
    look.prepare_cached("SELECT number, entry FROM chat_entries WHERE chat = ? AND number > ? ORDER BY number")?;
  let mut rows = find.query([sql(chat), sql(after)])?;
  while let Some(row) = rows.next()? {
    let (number, text) = (number(row, 0)?, row.get_ref(1)?.as_str()?);
    let entry = serde_json::from_str(text).ok();
    if entry.is_none() {
      tracing::debug!(chat, number, "an entry of an unknown kind is left out");
    }
    if !visit(number, text.len(), entry) {
      break;
    }
  }
  Ok(())
}

/// The next entries after this number, and up to which number they go. There are none left if that is the same.
pub(super) fn after(look: &Connection, chat: ChatId, after: u64) -> rusqlite::Result<(Vec<Entry>, u64)> {
  let (mut entries, mut reached, mut size) = (Vec::new(), after, 0);
  walk(look, chat, after, |number, bytes, entry| {
    entries.extend(entry.map(|entry| pieces::rest(entry, after)));
    reached = number;
    size += bytes;
    size < MOST_AT_ONCE
  })?;
  Ok((entries, reached))
}

/// Where somebody goes on who has everything up to this number: there, or if the chat never came to that point, at the last
/// one before it.
pub(super) fn point(look: &Connection, chat: ChatId, at: u64) -> rusqlite::Result<u64> {
  let last = "SELECT coalesce(max(number), 0) FROM chat_entries WHERE chat = ? AND number <= ?";
  let mut point = look.query_row(last, [sql(chat), sql(at)], |row| number(row, 0))?;
  walk(look, chat, at, |number, _, entry| {
    // In the middle of a text whose pieces were joined.
    if entry.is_some_and(|entry| number.saturating_sub(pieces::length(&entry.what)) < at) {
      point = at;
    }
    false
  })?;
  Ok(point)
}

/// All entries between these two, without them.
pub(super) fn between(
  look: &Connection,
  chat: ChatId,
  after: u64,
  before: u64,
  mut visit: impl FnMut(Entry),
) -> rusqlite::Result<()> {
  walk(look, chat, after, |number, _, entry| {
    let wanted = number < before;
    if let Some(entry) = entry.filter(|_| wanted) {
      visit(entry);
    }
    wanted
  })
}

pub(super) fn picture(look: &Connection, chat: ChatId, name: &str) -> rusqlite::Result<Option<Image>> {
  let find = "SELECT media_type, bytes FROM chat_pictures WHERE chat = ? AND name = ?";
  let found = look.query_row(find, params![sql(chat), name], |row| {
    Ok(Image {
      media_type: row.get(0)?,
      bytes: row.get_ref(1)?.as_blob()?.into(),
    })
  });
  found.optional()
}

/// Those of these texts that are there, by their hashes.
pub(super) fn texts(look: &Connection, chat: ChatId, hashes: Vec<String>) -> rusqlite::Result<Texts> {
  let mut find = look.prepare_cached("SELECT text FROM chat_texts WHERE chat = ? AND hash = ?")?;
  let mut texts = Texts::new();
  for hash in hashes {
    let found = find.query_row(params![sql(chat), hash], |row| Ok(row.get_ref(0)?.as_str()?.into()));
    texts.extend(found.optional()?.map(|text| (hash, text)));
  }
  Ok(texts)
}

/// The changed files. A list that cannot be read is from a newer version, and the chat goes on without it.
fn files(look: &Connection, chat: ChatId) -> rusqlite::Result<Files> {
  let find = "SELECT files FROM chat_files WHERE chat = ?";
  let found = look.query_row(find, [sql(chat)], |row| {
    let files = serde_json::from_str(row.get_ref(0)?.as_str()?);
    Ok(files.unwrap_or_else(|error| {
      tracing::error!(%error, chat, "the changed files of a chat cannot be read");
      Files::default()
    }))
  });
  Ok(found.optional()?.unwrap_or_default())
}

pub(super) fn session(
  look: &Connection,
  chat: ChatId,
  agent: &str,
  account: &str,
) -> rusqlite::Result<Option<Session>> {
  let find = "SELECT session, turn FROM chat_sessions WHERE chat = ? AND agent = ? AND account = ?";
  let found = look.query_row(find, params![sql(chat), agent, account], |row| {
    Ok(Session {
      agent: agent.into(),
      account: account.into(),
      name: row.get(0)?,
      turn: number(row, 1)?,
    })
  });
  found.optional()
}

/// Where a chat goes on.
#[derive(Default)]
pub(super) struct Found {
  pub last: u64,
  /// The last turn did not come to its end.
  pub unanswered: bool,
  /// Those that are not as they were.
  pub files: Files,
}

/// `None` if there is no such chat.
pub(super) fn find(look: &Connection, chat: ChatId) -> rusqlite::Result<Option<Found>> {
  let there = look.query_row("SELECT 1 FROM chats WHERE id = ?", [sql(chat)], |_| Ok(()));
  if there.optional()?.is_none() {
    return Ok(None);
  }
  let mut backwards = look.prepare("SELECT number, entry FROM chat_entries WHERE chat = ? ORDER BY number DESC")?;
  let mut rows = backwards.query([sql(chat)])?;
  let mut found = Found {
    files: files(look, chat)?,
    ..Found::default()
  };
  while let Some(row) = rows.next()? {
    found.last = found.last.max(number(row, 0)?);
    // What a helper did can stand behind the end.
    if let Ok(What::Ended(ended)) = serde_json::from_str(row.get_ref(1)?.as_str()?).map(|entry: Entry| entry.what) {
      found.unanswered = ended != Ended::Done;
      break;
    }
  }
  Ok(Some(found))
}

/// Called once by each runner, before it opens any chat. Everything that has no end is ended, because the runner itself
/// ended the last time, and before that end stands what was `settled` of its last calls. This gives the number behind which
/// those of this runner begin.
pub(super) fn start(change: &Transaction, now: u64, mut settled: HashMap<ChatId, Settled>) -> rusqlite::Result<u64> {
  let count = "UPDATE chat_starts SET count = count + 1 RETURNING count";
  let base = change.query_row(count, [], |row| number(row, 0))? * NUMBERS;
  // A call can go on after the end of its turn. Of such a chat nothing is open, and we begin with the last entry.
  let mut find = change.prepare(
    "SELECT id, coalesce(open, (SELECT max(number) FROM chat_entries WHERE chat = id), 0) FROM chats
     WHERE open IS NOT NULL OR id IN (SELECT chat FROM chat_notes)",
  )?;
  let chats: Vec<(ChatId, u64)> = find
    .query_map([], |row| Ok((number(row, 0)?, number(row, 1)?)))?
    .collect::<Result<_, _>>()?;
  for (chat, open) in chats {
    let (mut last, mut turn) = (open, None);
    let (mut questions, mut helpers) = (BTreeSet::new(), BTreeSet::new());
    walk(change, chat, open.saturating_sub(1), |number, _, entry| {
      last = number;
      match entry.map(|entry| entry.what) {
        Some(What::Begun(_)) => turn = Some(What::Ended(Ended::Interrupted)),
        Some(What::Ended(_)) => turn = None,
        Some(What::Asked { .. }) => {
          questions.insert(number);
        }
        Some(What::Answered { question, .. } | What::Withdrawn { question }) => {
          questions.remove(&question);
        }
        Some(What::Helped(Helped { helper, what })) => {
          match what {
            HelperNews::Begun { .. } => helpers.insert(helper),
            HelperNews::Ended(_) => helpers.remove(&helper),
            HelperNews::Step(_) => false,
          };
        }
        _ => {}
      }
      true
    })?;
    let Settled { calls, files, texts } = settled.remove(&chat).unwrap_or_default();
    if !calls.is_empty() {
      save_files(change, sql(chat), &files, &texts)?;
    }
    let calls = calls.into_iter().map(What::Changed);
    let questions = questions.into_iter().map(|question| What::Withdrawn { question });
    let helpers = helpers.into_iter().map(|helper| {
      let what = HelperNews::Ended(Ended::Interrupted);
      What::Helped(Helped { helper, what })
    });
    let ends = calls.chain(questions).chain(helpers).chain(turn);
    for (what, number) in ends.zip(last.max(base) + 1..) {
      let entry = Entry {
        number,
        at: now,
        what,
        pictures: Vec::new(),
      };
      insert(change, chat, &entry)?;
    }
  }
  change.execute("UPDATE chats SET open = NULL", [])?;
  change.execute("DELETE FROM chat_notes", [])?;
  Ok(base)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn conversation_title_is_the_beginning_of_the_first_message() {
    assert_eq!(title("\n  Fix the login  \nIt is broken."), "Fix the login");
    assert_eq!(title(" \n "), "");
    let long = "Look at the way in which the window is told about a change of the settings, and make it simpler.";
    assert_eq!(
      title(long),
      "Look at the way in which the window is told about a change…"
    );
    assert_eq!(title(&"ü".repeat(61)), format!("{}…", "ü".repeat(60)));
  }
}
