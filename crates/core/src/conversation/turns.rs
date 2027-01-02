use std::collections::{BTreeSet, HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use simpleharness_link::chat::{Changed, ChatId, Entry, What};
use simpleharness_link::question::Who;

use super::changes::kept::Kept;
use super::changes::{Texts, WithMark};
use super::database::{json, raw, sql};
use super::kind::Kind;

pub(crate) const TABLES: &str = "
  CREATE TABLE chat_turns (
    chat INTEGER NOT NULL REFERENCES chats ON DELETE CASCADE,
    begun INTEGER NOT NULL,
    files TEXT NOT NULL,
    PRIMARY KEY (chat, begun)
  ) STRICT;

  CREATE TABLE chat_turn_texts (
    -- The oldest have the smallest, and go first when there are too many.
    id INTEGER PRIMARY KEY,
    chat INTEGER NOT NULL,
    turn INTEGER NOT NULL,
    hash TEXT NOT NULL,
    -- In front of the text, so that nobody reads all of these to add up how long they are.
    bytes INTEGER NOT NULL,
    text TEXT NOT NULL,
    UNIQUE (chat, turn, hash),
    FOREIGN KEY (chat, turn) REFERENCES chat_turns ON DELETE CASCADE
  ) STRICT;

  ALTER TABLE chats ADD COLUMN turns_kept_after INTEGER NOT NULL DEFAULT 0;
  UPDATE chats SET turns_kept_after = coalesce((SELECT max(number) FROM chat_entries WHERE chat = chats.id), 0);
";

const MOST_KEPT: u64 = 64 * 1024 * 1024;

#[derive(Clone, Debug)]
pub(super) struct Turn {
  pub begun: u64,
  pub files: Kept,
  pub texts: Texts,
}

impl Turn {
  pub fn begun(begun: u64) -> Self {
    Self {
      begun,
      files: Kept::default(),
      texts: Texts::new(),
    }
  }
}

pub(super) fn save(change: &Transaction, chat: ChatId, turn: &Turn) -> rusqlite::Result<()> {
  save_within(change, chat, turn, MOST_KEPT)
}

fn save_within(change: &Transaction, chat: ChatId, turn: &Turn, most: u64) -> rusqlite::Result<()> {
  write(change, chat, turn.begun, &turn.files)?;
  let mut add = change
    .prepare_cached("INSERT OR IGNORE INTO chat_turn_texts (chat, turn, hash, bytes, text) VALUES (?, ?, ?, ?, ?)")?;
  let mut added = 0;
  for hash in turn.files.hashes() {
    if let Some(text) = turn.texts.get(hash) {
      let bytes = sql(text.len() as u64);
      added += add.execute(params![sql(chat), sql(turn.begun), hash, bytes, &**text])?;
    }
  }
  forget_keys(change, chat, turn)?;
  if added == 0 {
    return Ok(());
  }
  let mut forget = change.prepare_cached(
    "DELETE FROM chat_turn_texts WHERE id IN (
       SELECT id FROM (
         SELECT id, sum(bytes) OVER (ORDER BY id DESC) AS with_all_newer FROM chat_turn_texts WHERE chat = ?
       ) WHERE with_all_newer > ?)",
  )?;
  forget.execute([sql(chat), sql(most)])?;
  Ok(())
}

fn write(change: &Transaction, chat: ChatId, begun: u64, files: &Kept) -> rusqlite::Result<()> {
  // Not `INSERT OR REPLACE`, with which its texts would go.
  let mut write = change.prepare_cached(
    "INSERT INTO chat_turns VALUES (?, ?, ?) ON CONFLICT (chat, begun) DO UPDATE SET files = excluded.files",
  )?;
  write.execute(params![sql(chat), sql(begun), json(files)?])?;
  let mut remove = change.prepare_cached(
    "DELETE FROM chat_turn_texts
     WHERE chat = ? AND turn = ? AND hash NOT IN (SELECT value FROM json_each(?))",
  )?;
  remove.execute(params![sql(chat), sql(begun), json(&files.hashes())?])?;
  Ok(())
}

/// A file can have had another name before it became one with keys, and its texts from then are kept.
fn forget_keys(change: &Transaction, chat: ChatId, turn: &Turn) -> rusqlite::Result<()> {
  let mut places = BTreeSet::new();
  turn.files.clone().mark_keys(&mut places);
  if places.is_empty() {
    return Ok(());
  }
  let turns = turns(change, chat, 0)?.into_iter().rev();
  for (begun, files) in turns.filter(|(begun, _)| *begun < turn.begun) {
    let mut marked = files.clone();
    marked.mark_keys(&mut places);
    if marked != files {
      write(change, chat, begun, &marked)?;
    }
  }
  Ok(())
}

fn turns(look: &Connection, chat: ChatId, from: u64) -> rusqlite::Result<Vec<(u64, Kept)>> {
  let mut find =
    look.prepare_cached("SELECT begun, files FROM chat_turns WHERE chat = ? AND begun >= ? ORDER BY begun")?;
  let mut rows = find.query([sql(chat), sql(from)])?;
  let mut turns = Vec::new();
  while let Some(row) = rows.next()? {
    match serde_json::from_str(row.get_ref(1)?.as_str()?) {
      Ok(files) => turns.push((row.get(0).map(i64::unsigned_abs)?, files)),
      Err(error) => tracing::error!(%error, chat, "what a turn has made of files cannot be read"),
    }
  }
  Ok(turns)
}

pub(super) fn with_mark(look: &Connection, chat: ChatId) -> rusqlite::Result<WithMark> {
  let mut names = WithMark::default();
  let turns = turns(look, chat, 0)?;
  turns.iter().for_each(|(_, files)| files.with_mark(&mut names));
  Ok(names)
}

pub(super) fn since(look: &Connection, chat: ChatId, from: u64) -> rusqlite::Result<Kept> {
  let mut since = Kept::default();
  let kept_after = "SELECT turns_kept_after FROM chats WHERE id = ?";
  // Somebody can delete the chat at this moment, and whoever goes on finds that nothing is left.
  let kept_after = look.query_row(kept_after, [sql(chat)], |row| row.get(0).map(i64::unsigned_abs));
  let kept_after: u64 = kept_after.optional()?.unwrap_or_default();
  raw(look, chat, from.saturating_sub(1), |number, entry| {
    if number <= kept_after
      && Kind::of(entry) == Kind::Changed
      && let Ok(Entry {
        what: What::Changed(Changed { files, .. }),
        ..
      }) = serde_json::from_str(entry)
    {
      files.into_iter().for_each(|file| since.add_changed_before_kept(file));
    }
    number < kept_after
  })?;
  for (_, files) in turns(look, chat, from)? {
    since.then(&files);
  }
  Ok(since)
}

pub(super) fn texts(look: &Connection, chat: ChatId, from: u64, of: &Kept) -> rusqlite::Result<Texts> {
  let find = "SELECT text FROM chat_turn_texts WHERE chat = ? AND turn >= ? AND hash = ? LIMIT 1";
  let mut find = look.prepare_cached(find)?;
  let mut texts = HashMap::new();
  for hash in of.hashes() {
    let mut found = find.query(params![sql(chat), sql(from), hash])?;
    if let Some(row) = found.next()? {
      texts.insert(hash.to_owned(), row.get_ref(0)?.as_str()?.into());
    }
  }
  Ok(texts)
}

pub(super) fn who_changed(
  look: &Connection,
  chat: ChatId,
  before: u64,
  places: &BTreeSet<String>,
) -> rusqlite::Result<HashMap<String, Who>> {
  let mut who = HashMap::new();
  for (begun, files) in turns(look, chat, 0)? {
    if begun < before {
      let known = places
        .iter()
        .filter_map(|place| Some((place, files.who_changed(place)?)));
      who.extend(known.map(|(place, by)| (place.clone(), by.clone())));
    }
  }
  Ok(who)
}

/// Nobody can go back to anything behind `from` any more, so all that was made there of files becomes one turn, but for
/// the places that are as they were. It has to know the entries that go.
pub(super) fn go_back(
  change: &Transaction,
  chat: ChatId,
  from: u64,
  put_back: &BTreeSet<String>,
) -> rusqlite::Result<()> {
  let mut since = since(change, chat, from)?;
  since.without(put_back);
  let mut begun = from;
  if !since.is_empty() {
    write(change, chat, from, &since)?;
    change.execute(
      "UPDATE OR IGNORE chat_turn_texts SET turn = ?1
       WHERE chat = ?2 AND turn > ?1 AND hash IN (SELECT value FROM json_each(?3))",
      params![sql(from), sql(chat), json(&since.hashes())?],
    )?;
    begun += 1;
  }
  change.execute(
    "DELETE FROM chat_turns WHERE chat = ? AND begun >= ?",
    [sql(chat), sql(begun)],
  )?;
  Ok(())
}

/// Only of files with these names, like the list of changes of the new chat: a turn can have some of messages that are gone.
pub(super) fn copy(
  change: &Transaction,
  old: ChatId,
  new: ChatId,
  before: u64,
  in_small_letters: &HashSet<String>,
) -> rusqlite::Result<()> {
  let turns = "INSERT INTO chat_turns SELECT ?1, begun, files FROM chat_turns WHERE chat = ?2 AND begun < ?3";
  change.execute(turns, [sql(new), sql(old), sql(before)])?;
  let texts = "INSERT INTO chat_turn_texts (chat, turn, hash, bytes, text)
               SELECT ?1, turn, hash, bytes, text FROM chat_turn_texts WHERE chat = ?2 AND turn < ?3 ORDER BY id";
  change.execute(texts, [sql(new), sql(old), sql(before)])?;
  for (begun, files) in self::turns(change, new, 0)? {
    let named = files.only_named(in_small_letters);
    if named != files {
      write(change, new, begun, &named)?;
    }
  }
  let kept_after = "UPDATE chats SET turns_kept_after = (SELECT turns_kept_after FROM chats WHERE id = ?) WHERE id = ?";
  change.execute(kept_after, [sql(old), sql(new)])?;
  Ok(())
}

#[cfg(test)]
mod tests {
  use serde_json::json;
  use simpleharness_link::approval::Mode;

  use super::super::database;
  use super::*;
  use crate::store::Store;

  fn turn(begun: u64, texts: &[&str]) -> Turn {
    let kept = texts.iter().map(|text| {
      let was = json!({"full": text, "shown": text, "hash": text, "bytes": text.len()});
      let file = json!({"was": was, "is": null, "keys": false, "who": {"agent": "Codex"}});
      (text.to_string(), file)
    });
    let kept: serde_json::Map<_, _> = kept.collect();
    let texts = texts.iter().map(|text| (text.to_string(), (*text).into()));
    Turn {
      begun,
      files: serde_json::from_value(json!({"by_small_place": kept})).unwrap(),
      texts: texts.collect(),
    }
  }

  #[tokio::test]
  async fn going_back_keeps_only_so_much_and_forgets_the_oldest() {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::open(&folder.path().join("a.db")).unwrap();
    let kept = store.write(|change| {
      let begin = || database::begin(change, "app", Mode::Read, None, 1);
      let (chat, other) = (begin()?, begin()?);
      save_within(change, other, &turn(1, &["other"]), 10)?;
      let texts =
        "SELECT coalesce(group_concat(turn || text, ' ' ORDER BY id), '') FROM chat_turn_texts WHERE chat = ?";
      let texts = |chat| change.query_row(texts, [sql(chat)], |row| row.get::<_, String>(0));
      let mut left = Vec::new();
      for turn in [
        turn(1, &["aaaa"]),
        turn(2, &["aaaa"]),
        turn(2, &["aaaa", "bb"]),
        turn(3, &["c"]),
        turn(4, &["ddddddddd"]),
        turn(5, &["eeeeeeeeeee"]),
      ] {
        save_within(change, chat, &turn, 10)?;
        left.push(texts(chat)?);
      }
      left.push(texts(other)?);
      Ok(left)
    });
    let expected = [
      "1aaaa",
      "1aaaa 2aaaa",
      "1aaaa 2aaaa 2bb",
      "2aaaa 2bb 3c",
      "3c 4ddddddddd",
      "",
      "1other",
    ];
    assert_eq!(kept.await.unwrap(), expected);
  }
}
