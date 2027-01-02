use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, LazyLock};

use rusqlite::{Connection, OptionalExtension, Row, ToSql, Transaction, params};
use serde::Serialize;
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, Compacted, Entry, Listed, Now, Outcome, Picture, What};
use simpleharness_link::commands::Command;
use simpleharness_link::scripts::{ScriptEnded, ScriptNews};
use simpleharness_link::turn::{Ended, Helped, HelperNews};
use simpleharness_link::visible::seen;
use simpleharness_link::worktree::WorktreeId;

use super::back::forget;
use super::changes::notes::{Left, Note, Settled};
use super::changes::{Files, Texts};
use super::goal::{self, Kept};
use super::helpers::Open;
use super::later::{self, Plan};
use super::pieces;
use super::scripts;
use super::suggestion;
use super::turns::{self, Turn};
use super::waiting::{self, Entered, Slot, ToSave, WentBack};
use super::woken;
use crate::tools::Image;
use crate::tools::change::Meant;
use crate::worktrees::table::{self, COLUMNS as WORKTREE};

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
    -- How its last turn ended: done, failed, stopped or interrupted. NULL before the first.
    ended TEXT,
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

/// An entry is read as JSON only once its beginning says that it can be of the person: to read all of them takes seconds.
pub(crate) const WRITTEN: &str = r#"
  -- When the person has last written in it, in milliseconds since 1970, or when it began.
  ALTER TABLE chats ADD COLUMN written INTEGER NOT NULL DEFAULT 0;
  UPDATE chats SET written = max(begun, coalesce((
    SELECT max(
      CASE WHEN substr(entry, instr(entry, '"what":{"') + 9, 15) GLOB 'said":*'
        OR substr(entry, instr(entry, '"what":{"') + 9, 15) GLOB 'said_meanwhile"*'
        OR substr(entry, instr(entry, '"what":{"') + 9, 15) GLOB 'runs":*'
      THEN iif(entry ->> '$.planned_by' IS NULL AND entry ->> '$.what.runs.called' IS NULL, entry ->> '$.at', NULL)
      END
    ) FROM chat_entries WHERE chat = chats.id
  ), 0), coalesce((
    SELECT max(message ->> '$.sent_at') FROM chat_waiting
    WHERE chat = chats.id AND message ->> '$.script' IS NULL AND message ->> '$.command' IS NOT 'compact'
  ), 0));
"#;

/// A window may have seen entries that a crash took before they were saved, and their numbers must not come again. So
/// each start of the runner has its own, more than any chat gets until the next one.
const NUMBERS: u64 = 1 << 32;
const MOST_AT_ONCE: usize = 1024 * 1024;
pub(super) const LONGEST_TITLE: usize = 200;
const LONGEST_OF_A_MESSAGE: usize = 60;

/// SQLite has no `u64`. Only a number that a window makes up can be too large.
pub(super) fn sql(number: u64) -> i64 {
  i64::try_from(number).unwrap_or(i64::MAX)
}

fn number(row: &Row, column: usize) -> rusqlite::Result<u64> {
  row.get(column).map(i64::unsigned_abs)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Session {
  pub agent: String,
  pub account: String,
  pub name: Option<String>,
  pub turn: u64,
}

pub(super) struct Batch {
  pub chat: ChatId,
  pub entries: Vec<Entry>,
  pub pictures: Vec<(Picture, Image)>,
  pub session: Option<Session>,
  pub open: Option<u64>,
  pub written: Option<u64>,
  pub files: Option<Arc<Files>>,
  pub texts: Texts,
  pub turns: Vec<Turn>,
  pub over: Vec<u64>,
  pub mode: Option<Mode>,
  pub waiting: Option<ToSave>,
  pub untold: Option<woken::ToSave>,
  pub later: Option<later::ToSave>,
  pub goal: Option<goal::ToSave>,
  pub suggestion: Option<suggestion::ToSave>,
}

pub(super) fn begin(
  change: &Transaction,
  project: &str,
  mode: Mode,
  worktree: Option<WorktreeId>,
  now: u64,
) -> rusqlite::Result<ChatId> {
  let begin =
    "INSERT INTO chats (project, title, begun, changed, written, mode, worktree) VALUES (?1, '', ?2, ?2, ?2, ?3, ?4)";
  change.execute(begin, params![project, sql(now), name(mode), worktree.map(sql)])?;
  Ok(change.last_insert_rowid() as u64)
}

fn name(mode: Mode) -> &'static str {
  match mode {
    Mode::Read => "read",
    Mode::Write => "write",
    Mode::Autopilot => "autopilot",
  }
}

pub(super) fn name_of(outcome: Outcome) -> &'static str {
  match outcome {
    Outcome::Done => "done",
    Outcome::Failed => "failed",
    Outcome::Stopped => "stopped",
    Outcome::Interrupted => "interrupted",
  }
}

fn outcome(row: &Row, column: usize) -> rusqlite::Result<Option<Outcome>> {
  let name = row.get_ref(column)?.as_str_or_null()?;
  Ok(name.map(|name| match name {
    "done" => Outcome::Done,
    "failed" => Outcome::Failed,
    "stopped" => Outcome::Stopped,
    _ => Outcome::Interrupted,
  }))
}

/// Of the messages that wait, one that was planned and does not go counts as missed, but not one that somebody has stopped.
static LISTED: LazyLock<String> = LazyLock::new(|| {
  format!(
    "SELECT chats.id, chats.project, title, begun, changed, put_away, mode, ended, (
      SELECT max(message ->> '$.planned.was_for') FROM chat_waiting
      WHERE chat = chats.id AND (message ->> '$.planned.is_missed' OR why IS NOT NULL)
    ), (
      SELECT json_group_object(server, json(iif(is_on, 'true', 'false'))) FROM chat_servers WHERE chat = chats.id
    ), written, (
      SELECT agent FROM chat_sessions WHERE chat = chats.id ORDER BY turn DESC LIMIT 1
    ), {WORKTREE} FROM chats LEFT JOIN worktrees ON worktrees.id = chats.worktree"
  )
});

fn as_listed(row: &Row) -> rusqlite::Result<Listed> {
  Ok(Listed {
    id: number(row, 0)?,
    project: row.get(1)?,
    title: row.get(2)?,
    begun: number(row, 3)?,
    changed: number(row, 4)?,
    written: number(row, 10)?,
    put_away: row.get(5)?,
    mode: match row.get_ref(6)?.as_str()? {
      "autopilot" => Mode::Autopilot,
      "write" => Mode::Write,
      // Also for anything that we did not write there: it must not allow more than it says.
      _ => Mode::Read,
    },
    // The database does not know these six, so `List` adds them.
    now: Now::Idle,
    agent_at_work: None,
    last_agent: row.get(11)?,
    over_before: 0,
    still_open: Vec::new(),
    next_planned: None,
    agent_has_planned: false,
    ended: outcome(row, 7)?,
    missed: row.get::<_, Option<i64>>(8)?.map(i64::unsigned_abs),
    servers: serde_json::from_str(row.get_ref(9)?.as_str()?).unwrap_or_default(),
    worktree: table::listed(row, 12)?.map(Box::new),
  })
}

pub(super) fn list(look: &Connection, project: Option<&str>) -> rusqlite::Result<Vec<Listed>> {
  let wanted = match project {
    Some(_) => "chats.project = ?1",
    None => "?1 IS NULL",
  };
  let mut find = look.prepare_cached(&format!(
    "{} WHERE {wanted} ORDER BY changed DESC, chats.id DESC",
    *LISTED
  ))?;
  find.query_map([project], as_listed)?.collect()
}

pub(super) fn listed(look: &Connection, chat: ChatId) -> rusqlite::Result<Option<Listed>> {
  let mut find = look.prepare_cached(&format!("{} WHERE chats.id = ?", *LISTED))?;
  find.query_row([sql(chat)], as_listed).optional()
}

/// Without a title the next message would name the chat, so it keeps the one it has.
pub(super) fn rename(change: &Transaction, chat: ChatId, title: &str) -> rusqlite::Result<Option<ChatId>> {
  let rename = "UPDATE chats SET title = coalesce(nullif(?, ''), title) WHERE id = ?";
  let renamed = change.execute(rename, params![one_line(title), sql(chat)])?;
  Ok((renamed > 0).then_some(chat))
}

pub(super) fn put_away(change: &Transaction, chat: ChatId, away: bool) -> rusqlite::Result<Option<ChatId>> {
  set(change, chat, "put_away", away)
}

pub(super) fn set_mode(change: &Transaction, chat: ChatId, mode: Mode) -> rusqlite::Result<Option<ChatId>> {
  set(change, chat, "mode", name(mode))
}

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
  let of_waiting = batch.waiting.iter().flat_map(|waiting| &waiting.images);
  let of_later = batch.later.iter().flat_map(|later| &later.images);
  for (picture, image) in batch.pictures.iter().chain(of_waiting).chain(of_later) {
    let mut add = change.prepare_cached("INSERT OR IGNORE INTO chat_pictures VALUES (?, ?, ?, ?)")?;
    add.execute(params![chat, picture.name, picture.media_type, &*image.bytes])?;
  }
  for entry in &batch.entries {
    insert(change, batch.chat, entry)?;
    // The person finds a chat by their own words.
    if let What::Said(text) | What::Runs { text, called: None, .. } = &entry.what
      && entry.planned_by.is_none()
    {
      let name = "UPDATE chats SET title = ? WHERE id = ? AND title = ''";
      change.execute(name, params![title(text, entry.command.as_ref()), chat])?;
    }
  }
  // One that has waited has the time at which it was sent.
  if let Some(newest) = batch.entries.iter().map(|entry| entry.at).max() {
    let mut touch = change.prepare_cached("UPDATE chats SET changed = ?, open = ? WHERE id = ?")?;
    touch.execute(params![sql(newest), batch.open.map(sql), chat])?;
  }
  if let Some(written) = batch.written {
    let mut write = change.prepare_cached("UPDATE chats SET written = max(written, ?) WHERE id = ?")?;
    write.execute(params![sql(written), chat])?;
  }
  if let Some(files) = &batch.files {
    save_files(change, batch.chat, files, &batch.texts)?;
  }
  for turn in &batch.turns {
    turns::save(change, batch.chat, turn)?;
  }
  remove_notes(change, batch.chat, &batch.over)?;
  let mut pictures = BTreeSet::new();
  if let Some(waiting) = &batch.waiting {
    waiting::save(change, batch.chat, waiting)?;
    pictures.extend(waiting.pictures_let_go());
  }
  if let Some(untold) = &batch.untold {
    woken::save(change, batch.chat, untold)?;
  }
  if let Some(later) = &batch.later {
    later::save(change, batch.chat, later)?;
    pictures.extend(later.pictures_let_go());
  }
  if let Some(goal) = &batch.goal {
    goal::save(change, batch.chat, goal)?;
  }
  if let Some(suggestion) = &batch.suggestion {
    suggestion::save(change, batch.chat, suggestion)?;
  }
  // Each of the two tables can still name what the other one has let go.
  waiting::remove_pictures_without_a_name(change, batch.chat, pictures)?;
  if let Some(session) = &batch.session {
    if let Some(before) = self::session(change, batch.chat, &session.agent, &session.account)?.and_then(|it| it.name)
      && session.name.as_ref() != Some(&before)
    {
      forget(change, &before)?;
    }
    change.execute(
      "INSERT OR REPLACE INTO chat_sessions VALUES (?, ?, ?, ?, ?)",
      params![chat, session.agent, session.account, session.name, sql(session.turn)],
    )?;
  }
  if let Some(mode) = batch.mode {
    set_mode(change, batch.chat, mode)?;
  }
  Ok(())
}

pub(super) fn remove_notes(change: &Transaction, chat: ChatId, notes: &[u64]) -> rusqlite::Result<()> {
  // SQLite gives a number again as soon as its note is gone, and be it for another chat.
  let mut remove = change.prepare_cached("DELETE FROM chat_notes WHERE id = ? AND chat = ?")?;
  for note in notes {
    remove.execute([sql(*note), sql(chat)])?;
  }
  Ok(())
}

pub(super) fn save_files(change: &Transaction, chat: ChatId, files: &Files, texts: &Texts) -> rusqlite::Result<()> {
  let chat = sql(chat);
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

pub(super) fn add_note(change: &Transaction, chat: ChatId, note: &Note, what: &Meant) -> rusqlite::Result<u64> {
  let mut add = change.prepare_cached("INSERT INTO chat_notes (chat, note, texts) VALUES (?, ?, ?)")?;
  add.execute(params![sql(chat), json(note)?, json(&note.texts(what))?])?;
  Ok(change.last_insert_rowid() as u64)
}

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

pub(super) fn json(value: &impl Serialize) -> rusqlite::Result<String> {
  serde_json::to_string(value).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))
}

/// Saved in the form that a window gets. An old entry that can no longer be read in it is left out without an error.
pub(super) fn insert(change: &Transaction, chat: ChatId, entry: &Entry) -> rusqlite::Result<()> {
  let text = json(entry)?;
  let mut add = change.prepare_cached("INSERT INTO chat_entries VALUES (?, ?, ?)")?;
  add.execute(params![sql(chat), sql(entry.number), text])?;
  let ended = match &entry.what {
    What::Ended(ended) => Some(ended),
    // It was cut off with its runner, and so nobody goes on in this chat, although the turn before it can have been done.
    What::Helped(Helped {
      what: HelperNews::Ended(ended @ Ended::Interrupted),
      ..
    }) => Some(ended),
    _ => None,
  };
  if let Some(ended) = ended {
    set(change, chat, "ended", name_of(ended.into()))?;
  }
  Ok(())
}

fn one_line(text: &str) -> String {
  // The empty sign of Braille stands between words like a space, and is none for Unicode.
  let is_space = |letter: char| letter.is_whitespace() || letter == '\u{2800}';
  let word = |word: &str| -> String { seen(word).take(LONGEST_TITLE).collect() };
  let words = text.split(is_space).map(word).filter(|word| !word.is_empty());
  // Each has a letter at least, so no more of them are needed, however long the text is.
  let line = words.take(LONGEST_TITLE).collect::<Vec<_>>().join(" ");
  let line: String = line.chars().take(LONGEST_TITLE).collect();
  // Once more: an emoji of several can be cut in the middle.
  seen(line.trim_end()).collect()
}

pub(super) fn title(message: &str, command: Option<&Command>) -> String {
  let words = command
    .filter(|command| matches!(command, Command::Plan | Command::Goal))
    .and_then(|command| command.words(message));
  beginning(words.unwrap_or(message), LONGEST_OF_A_MESSAGE).unwrap_or_default()
}

pub(crate) fn beginning(text: &str, longest: usize) -> Option<String> {
  let line = text.lines().map(one_line).find(|line| !line.is_empty())?;
  let Some((end, next)) = line.char_indices().nth(longest) else {
    return Some(line);
  };
  // Together with the next letter, for that tells whether a word ends there.
  let words = line[..end + next.len_utf8()].rsplit_once(char::is_whitespace);
  let cut = words.map_or(&line[..end], |(words, _)| words);
  Some(seen(cut).chain(['…']).collect())
}

pub(super) fn raw(
  look: &Connection,
  chat: ChatId,
  after: u64,
  mut visit: impl FnMut(u64, &str) -> bool,
) -> rusqlite::Result<()> {
  let mut find =
    look.prepare_cached("SELECT number, entry FROM chat_entries WHERE chat = ? AND number > ? ORDER BY number")?;
  let mut rows = find.query([sql(chat), sql(after)])?;
  while let Some(row) = rows.next()?
    && visit(number(row, 0)?, row.get_ref(1)?.as_str()?)
  {}
  Ok(())
}

fn walk(
  look: &Connection,
  chat: ChatId,
  after: u64,
  mut visit: impl FnMut(u64, usize, Option<Entry>) -> bool,
) -> rusqlite::Result<()> {
  raw(look, chat, after, |number, text| {
    let entry = serde_json::from_str(text).ok();
    if entry.is_none() {
      tracing::debug!(chat, number, "an entry of an unknown kind is left out");
    }
    visit(number, text.len(), entry)
  })
}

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

/// Where somebody goes on who has everything up to this number: further back, if the chat never came so far.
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

pub(super) fn containing(look: &Connection, chat: ChatId, number: u64) -> rusqlite::Result<Option<Entry>> {
  let mut found = None;
  walk(look, chat, number.saturating_sub(1), |_, _, entry| {
    found = entry.filter(|entry| pieces::contains(entry, number));
    false
  })?;
  Ok(found)
}

/// `None` also if it is of an unknown kind.
pub(super) fn one(look: &Connection, chat: ChatId, number: u64) -> rusqlite::Result<Option<Entry>> {
  let mut find = look.prepare_cached("SELECT entry FROM chat_entries WHERE chat = ? AND number = ?")?;
  let found = find.query_row([sql(chat), sql(number)], |row| {
    Ok(serde_json::from_str(row.get_ref(0)?.as_str()?).ok())
  });
  Ok(found.optional()?.flatten())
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

/// In Base64.
pub(super) fn picture_sizes(look: &Connection, chat: ChatId) -> rusqlite::Result<HashMap<String, usize>> {
  let mut find = look.prepare_cached("SELECT name, length(bytes) FROM chat_pictures WHERE chat = ?")?;
  let sizes = find.query_map([sql(chat)], |row| {
    let bytes = row.get::<_, i64>(1)?.unsigned_abs() as usize;
    Ok((row.get(0)?, bytes.div_ceil(3) * 4))
  })?;
  sizes.collect()
}

pub(super) fn texts(look: &Connection, chat: ChatId, hashes: Vec<String>) -> rusqlite::Result<Texts> {
  let mut find = look.prepare_cached("SELECT text FROM chat_texts WHERE chat = ? AND hash = ?")?;
  let mut texts = Texts::new();
  for hash in hashes {
    let found = find.query_row(params![sql(chat), hash], |row| Ok(row.get_ref(0)?.as_str()?.into()));
    texts.extend(found.optional()?.map(|text| (hash, text)));
  }
  Ok(texts)
}

pub(super) fn files(look: &Connection, chat: ChatId) -> rusqlite::Result<Files> {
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

#[derive(Default)]
pub(super) struct Ends {
  pub last: u64,
  /// The last one that this version can read. A newer one may have added others behind it.
  pub newest: u64,
}

#[derive(Default)]
pub(super) struct Found {
  pub project: String,
  pub ends: Ends,
  pub outcome: Option<Outcome>,
  pub files: Files,
  pub waiting: Vec<Slot>,
  pub entered: Vec<Entered>,
  pub went_back: Vec<WentBack>,
  pub untold: Vec<woken::Slot>,
  pub later: Vec<Plan>,
  pub goal: Option<Kept>,
  pub suggestion: Option<suggestion::Kept>,
}

pub(super) fn find(look: &Connection, chat: ChatId) -> rusqlite::Result<Option<Found>> {
  let chats = "SELECT project, ended FROM chats WHERE id = ?";
  let known = look.query_row(chats, [sql(chat)], |row| Ok((row.get(0)?, outcome(row, 1)?)));
  let Some((project, outcome)) = known.optional()? else {
    return Ok(None);
  };
  Ok(Some(Found {
    project,
    ends: ends(look, chat)?,
    outcome,
    files: files(look, chat)?,
    waiting: waiting::find(look, chat)?,
    entered: waiting::find_entered(look, chat)?,
    went_back: waiting::find_went_back(look, chat)?,
    untold: woken::find(look, chat)?,
    later: later::find(look, chat)?,
    goal: goal::find(look, chat)?,
    suggestion: suggestion::find(look, chat)?,
  }))
}

pub(super) fn ends(look: &Connection, chat: ChatId) -> rusqlite::Result<Ends> {
  let mut ends = Ends::default();
  let mut backwards = look.prepare("SELECT number, entry FROM chat_entries WHERE chat = ? ORDER BY number DESC")?;
  let mut rows = backwards.query([sql(chat)])?;
  while let Some(row) = rows.next()? {
    let number = number(row, 0)?;
    ends.last = ends.last.max(number);
    if serde_json::from_str::<Entry>(row.get_ref(1)?.as_str()?).is_ok() {
      ends.newest = number;
      break;
    }
  }
  Ok(ends)
}

/// Called once by each runner, before it opens any chat, for it ends everything that has no end. The numbers of this
/// runner come after the one that it gives. What it ends has ended when it was last heard of, for nobody knows how long the
/// runner before it is gone.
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
    let (mut last, mut heard, mut works, mut sums_up) = (open, now, false, false);
    let (mut questions, mut helpers, mut runs) = (BTreeSet::new(), BTreeMap::new(), BTreeSet::new());
    walk(change, chat, open.saturating_sub(1), |number, _, entry| {
      last = number;
      let Some(entry) = entry else { return true };
      heard = entry.at;
      match entry.what {
        What::Begun(_) => works = true,
        What::Ended(_) => works = false,
        What::Compacts { .. } => sums_up = true,
        What::Compacted(_) => sums_up = false,
        What::Asked { .. } => {
          questions.insert(number);
        }
        What::Runs { .. } => _ = runs.insert(number),
        What::OfScript {
          run,
          what: ScriptNews::Ended(_),
        } => _ = runs.remove(&run),
        What::Answered { question, .. } | What::Withdrawn { question } => {
          questions.remove(&question);
        }
        What::Helped(Helped { helper, what }) => match what {
          HelperNews::Begun { .. } => {
            helpers.insert(helper, Open::begins(entry.at, helper, what));
          }
          HelperNews::Ended(_) => {
            helpers.remove(&helper);
          }
          _ => {
            helpers
              .entry(helper)
              .and_modify(|open: &mut Open| open.last_heard = entry.at);
          }
        },
        _ => {}
      }
      true
    })?;
    let Settled { calls, files, texts } = settled.remove(&chat).unwrap_or_default();
    if !calls.is_empty() {
      save_files(change, chat, &files, &texts)?;
    }
    let first = last.max(base) + 1;
    let (calls, kept): (Vec<_>, Vec<_>) = calls.into_iter().unzip();
    for (files, begun) in kept.into_iter().zip(first..) {
      let texts = texts.clone();
      turns::save(change, chat, &Turn { begun, files, texts })?;
    }
    let (woken, given) = match works || sums_up {
      true => (woken::take_given(change, chat)?, waiting::take_given(change, chat)?),
      false => (None, Vec::new()),
    };
    // It can be in the middle of the turn.
    let turn = [
      sums_up.then_some(What::Compacted(Compacted::Interrupted)),
      works.then_some(What::Ended(Ended::Interrupted)),
    ];
    let turn = turn.into_iter().flatten();
    let calls = calls.into_iter().map(What::Changed);
    let questions = questions.into_iter().map(|question| What::Withdrawn { question });
    let ended = |(helper, open): (&u32, &Open)| {
      let what = HelperNews::Ended(Ended::Interrupted);
      (open.last_heard, What::Helped(Helped { helper: *helper, what }))
    };
    let ended: Vec<_> = helpers.iter().map(ended).collect();
    for (open, number) in helpers.into_values().zip(first..) {
      open.leave(change, chat, number)?;
    }
    let runs = runs.into_iter().map(|run| What::OfScript {
      run,
      what: ScriptNews::Ended(ScriptEnded::Interrupted),
    });
    let given = given.into_iter().map(|(number, letter)| {
      let of_plan = (letter.planned_by(), letter.planned.is_some());
      let waited_as = letter.waited_as(number).collect();
      let what = What::SaidMeanwhile(letter.text);
      (
        letter.sent_at.unwrap_or(heard),
        what,
        letter.pictures,
        of_plan,
        waited_as,
        letter.device,
      )
    });
    let alone = |(at, what)| (at, what, Vec::new(), (None, false), Vec::new(), None);
    let with_time = |what| (heard, what, Vec::new(), (None, false), Vec::new(), None);
    let before_helpers = calls.chain(questions).chain(woken).map(with_time).chain(given);
    let ends = before_helpers
      .chain(ended.into_iter().map(alone))
      .chain(turn.map(with_time))
      .chain(runs.map(with_time));
    for ((at, what, pictures, (planned_by, was_planned), waited_as, device), number) in ends.zip(first..) {
      let entry = Entry {
        thinking_since: None,
        number,
        at,
        what,
        pictures,
        planned_by,
        was_planned,
        command: None,
        device,
      };
      insert(change, chat, &entry)?;
      for waited_as in waited_as {
        let entry = number;
        waiting::save_entered(change, chat, &Entered { waited_as, entry })?;
      }
    }
  }
  change.execute("UPDATE chats SET open = NULL", [])?;
  change.execute("DELETE FROM chat_notes", [])?;
  scripts::forget_what_waits(change)?;
  woken::no_helper_reads(change)?;
  woken::chats::nothing_is_in_two_chats(change)?;
  Ok(base)
}

#[cfg(test)]
mod tests {
  use super::*;

  fn title(message: &str) -> String {
    super::title(message, None)
  }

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
    let words = format!("{} {}", "a".repeat(30), "b".repeat(29));
    assert_eq!(title(&format!("{words} c")), format!("{words}…"));
    assert_eq!(title(&format!("{words}b")), format!("{}…", "a".repeat(30)));
    assert_eq!(title("\u{200b}\u{202e}\nFix\u{a0}the\u{2028}login"), "Fix the login");
    let release = Command::Skill {
      name: "release".into(),
      file: String::new(),
    };
    for (command, message, title) in [
      (Command::Plan, "/plan Skip blank lines", "Skip blank lines"),
      (Command::Goal, "/goal All tests pass", "All tests pass"),
      (release, "/release only a patch", "/release only a patch"),
      (Command::Review, "/review", "/review"),
    ] {
      assert_eq!(super::title(message, Some(&command)), title);
    }
  }

  #[test]
  fn conversation_title_is_one_line_that_can_be_read() {
    for (written, title) in [
      (" Fix\r\n\r\n the\tlogin\u{85}now ", "Fix the login now"),
      ("a\u{202e}cod.exe\u{202c} \u{2066}b\u{2069}", "acod.exe b"),
      ("a \u{200b}\u{feff} b\u{0}c\u{1b}[31m", "a bc[31m"),
      (
        "e\u{301}te\u{301} 🚢 \u{5e9}\u{5dc}",
        "e\u{301}te\u{301} 🚢 \u{5e9}\u{5dc}",
      ),
      // A family, a Persian word of two parts, the colour of a heart, and the flag of Scotland.
      (
        "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467} \u{645}\u{6cc}\u{200c}\u{62e}\u{648}\u{627}\u{647}\u{645}",
        "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467} \u{645}\u{6cc}\u{200c}\u{62e}\u{648}\u{627}\u{647}\u{645}",
      ),
      (
        "\u{2764}\u{fe0f} \u{1f3f4}\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f}",
        "\u{2764}\u{fe0f} \u{1f3f4}\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f}",
      ),
      ("a\u{200d}b\u{200c} c\u{fe0f}", "ab c"),
      ("\u{2800}", ""),
      ("\u{2813}\u{2800}\u{280a}", "\u{2813} \u{280a}"),
      ("\u{2060}\n\u{ad}", ""),
      ("", ""),
    ] {
      assert_eq!(one_line(written), title, "{written:?}");
    }
    assert_eq!(one_line(&"ü".repeat(201)), "ü".repeat(200));
    assert_eq!(one_line(&"a \n".repeat(1000)).len(), 199);
  }

  #[test]
  fn conversation_title_that_is_cut_ends_with_something_to_be_seen() {
    let family = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}";
    let cut = "\u{1f468}\u{200d}\u{1f469}";
    for (length, function) in [(200, one_line as fn(&str) -> String), (60, title)] {
      let start = "ü".repeat(length - 4);
      let made = function(&format!("{start}{family}"));
      assert_eq!(made.trim_end_matches('…'), format!("{start}{cut}"));
    }
  }
}
