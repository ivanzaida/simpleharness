use std::collections::{BTreeSet, HashSet};

use rusqlite::{Connection, Transaction, params};
use simpleharness_link::changes::Edited;
use simpleharness_link::chat::{Changed, ChatId, Entry, Listed, Message, Outcome, What};
use simpleharness_link::messages::Until;
use simpleharness_link::turn::{Ended, Helped, HelperNews};

use super::back::Said;
use super::database::{self, LONGEST_TITLE, beginning, files, insert, json, listed, name_of, raw, sql};
use super::kind::{self, Kind, names_pictures};
use super::{ChatError, pieces};

/// With `Until::Before` that message comes too, for it is not in the new chat.
pub(super) type Begun = (Listed, Option<Message>);

/// All of the old chat that is copied has to be saved.
pub(super) fn begin_from(
  change: &Transaction,
  old: ChatId,
  until: Until,
  now: u64,
) -> rusqlite::Result<Result<Begun, ChatError>> {
  let Some(chat) = listed(change, old)? else {
    return Ok(Err(ChatError::Gone));
  };
  let (end, message) = match until {
    Until::Before(number) => match Said::find(change, old, number)? {
      Some(said) => (number, Some(said.load(change, old)?)),
      None => return Ok(Err(ChatError::MessageGone)),
    },
    Until::Through(number) => match end_of_reply(change, old, number)? {
      Some(end) => (end, None),
      None => return Ok(Err(ChatError::ReplyGone)),
    },
  };
  let copied = Copied::up_to(change, old, end)?;
  let title = next_name(change, &chat, copied.goes_on_from.as_deref())?;
  let new = database::begin(change, &chat.project, chat.mode, now)?;
  let name = "UPDATE chats SET title = ?, ended = ? WHERE id = ?";
  change.execute(name, params![title, copied.outcome.map(name_of), sql(new)])?;
  copied.put_into(change, old, new)?;

  let stopped = copied.open.iter().map(|helper| {
    What::Helped(Helped {
      helper: *helper,
      what: HelperNews::Ended(Ended::Stopped),
    })
  });
  let from = What::GoesOnFrom {
    chat: old,
    title: chat.title,
  };
  let ends = stopped.chain((copied.last > 0).then_some(from));
  let mut next = copied.last + 1;
  for what in ends {
    let entry = Entry {
      number: next,
      at: now,
      what,
      pictures: Vec::new(),
    };
    insert(change, new, &entry)?;
    next += 1;
  }
  // Who has lost its session there has lost it here, and all others lose it now.
  let sessions = "INSERT INTO chat_sessions
                  SELECT ?1, agent, account, NULL, iif(session IS NULL AND turn < ?2, turn, ?3)
                  FROM chat_sessions WHERE chat = ?4";
  change.execute(sessions, [sql(new), sql(copied.end), sql(next), sql(old)])?;
  Ok(listed(change, new)?.map(|chat| (chat, message)).ok_or(ChatError::Gone))
}

/// The number of what comes behind the reply to which this one belongs. `None` if it belongs to none.
fn end_of_reply(look: &Connection, chat: ChatId, number: u64) -> rusqlite::Result<Option<u64>> {
  let (mut found, mut end, mut last) = (false, None, 0);
  raw(look, chat, number.saturating_sub(1), |at, entry| {
    let kind = Kind::of(entry);
    let is_of_a_reply = match kind {
      Kind::Said | Kind::GoesOnFrom => false,
      Kind::Begun => !found,
      _ => true,
    };
    if !found {
      // The pieces of a text are joined, and this can be the number of one of them.
      let is_in = |entry: Entry| at.saturating_sub(pieces::length(&entry.what)) < number;
      let covers = at == number || serde_json::from_str(entry).is_ok_and(is_in);
      found = number > 0 && covers && is_of_a_reply;
      last = at;
      return found;
    }
    match is_of_a_reply {
      true => last = at,
      false => end = Some(at),
    }
    is_of_a_reply
  })?;
  Ok(found.then(|| end.unwrap_or(last + 1)))
}

#[derive(Default)]
struct Copied {
  /// Everything before this number.
  end: u64,
  last: u64,
  /// If two chats had the same session, each agent would know what is said in the other, and lose it with the other.
  sessions: Vec<u64>,
  open: BTreeSet<u32>,
  pictures: BTreeSet<String>,
  /// In small letters.
  files: HashSet<String>,
  outcome: Option<Outcome>,
  goes_on_from: Option<String>,
}

impl Copied {
  fn up_to(look: &Connection, chat: ChatId, end: u64) -> rusqlite::Result<Self> {
    let mut copied = Self { end, ..Self::default() };
    let mut before = None;
    raw(look, chat, 0, |number, entry| {
      let kind = Kind::of(entry);
      if kind == Kind::GoesOnFrom
        && let Some(What::GoesOnFrom { title, .. }) = read(entry)
      {
        copied.goes_on_from = Some(title);
      }
      if number < end {
        before = (kind == Kind::GoesOnFrom).then_some((number, copied.last));
        copied.add(number, kind, entry);
      } else if kind == Kind::Changed {
        copied.follow(entry);
      }
      true
    })?;
    // The new one says itself from where it goes on.
    if let Some((number, last)) = before {
      (copied.end, copied.last) = (number, last);
    }
    Ok(copied)
  }

  fn add(&mut self, number: u64, kind: Kind, entry: &str) {
    self.last = number;
    if names_pictures(entry)
      && let Ok(Entry { pictures, .. }) = serde_json::from_str(entry)
    {
      self.pictures.extend(pictures.into_iter().map(|picture| picture.name));
    }
    match kind {
      Kind::Session | Kind::Helped(_, kind::Helped::Session) => self.sessions.push(number),
      Kind::Helped(helper, kind::Helped::Begun) => _ = self.open.insert(helper),
      Kind::Helped(helper, kind::Helped::Ended) => _ = self.open.remove(&helper),
      Kind::Changed => {
        for Edited { path, from, .. } in changed(entry) {
          let names = [Some(path), from].into_iter().flatten();
          self.files.extend(names.map(|name| name.to_lowercase()));
        }
      }
      Kind::Ended => {
        if let Some(What::Ended(ended)) = read(entry) {
          self.outcome = Some(Outcome::from(&ended));
        }
      }
      _ => {}
    }
  }

  /// Where a file has gone since: the list of changes knows it only by its first and its last name.
  fn follow(&mut self, entry: &str) {
    for Edited { path, from, .. } in changed(entry) {
      if from.is_some_and(|from| self.files.contains(&from.to_lowercase())) {
        self.files.insert(path.to_lowercase());
      }
    }
  }

  fn put_into(&self, change: &Transaction, old: ChatId, new: ChatId) -> rusqlite::Result<()> {
    let (from, to) = (sql(old), sql(new));
    let entries = "INSERT INTO chat_entries
                   SELECT ?1, number, entry FROM chat_entries
                   WHERE chat = ?2 AND number < ?3 AND number NOT IN (SELECT value FROM json_each(?4))";
    change.execute(entries, params![to, from, sql(self.end), json(&self.sessions)?])?;
    let pictures = "INSERT INTO chat_pictures
                    SELECT ?1, name, media_type, bytes FROM chat_pictures
                    WHERE chat = ?2 AND name IN (SELECT value FROM json_each(?3))";
    change.execute(pictures, params![to, from, json(&self.pictures)?])?;

    let files = files(change, old)?.named(&self.files);
    let texts = "INSERT INTO chat_texts
                 SELECT ?1, hash, text FROM chat_texts
                 WHERE chat = ?2 AND hash IN (SELECT value FROM json_each(?3))";
    let kept: BTreeSet<_> = files.kept().collect();
    change.execute(texts, params![to, from, json(&kept)?])?;
    change.execute("INSERT INTO chat_files VALUES (?, ?)", params![to, json(&files)?])?;
    Ok(())
  }
}

fn read(entry: &str) -> Option<What> {
  serde_json::from_str::<Entry>(entry).ok().map(|entry| entry.what)
}

fn changed(entry: &str) -> Vec<Edited> {
  match read(entry) {
    Some(What::Changed(Changed { files, .. })) => files,
    _ => Vec::new(),
  }
}

/// `goes_on_from` is the title from which that of `chat` was made, if it was made here.
fn next_name(look: &Connection, chat: &Listed, goes_on_from: Option<&str>) -> rusqlite::Result<String> {
  if chat.title.is_empty() {
    return Ok(String::new());
  }
  let mut find = look.prepare("SELECT title FROM chats WHERE project = ?")?;
  let taken = find.query_map([&chat.project], |row| row.get(0))?;
  let taken = taken.collect::<rusqlite::Result<HashSet<String>>>()?;
  let made = goes_on_from.and_then(|from| made_from(&chat.title, from));
  let (name, last) = made.unwrap_or((&chat.title, 1));
  let with = |number: u64| {
    let number = format!(" {number}");
    let room = LONGEST_TITLE - number.len();
    let name = match name.chars().count() > room {
      // It says with one more letter that it was cut.
      true => beginning(name, room - 1).unwrap_or_default(),
      false => name.to_owned(),
    };
    name + &number
  };
  let mut names = (last + 1..).map(with);
  Ok(names.find(|name| !taken.contains(name)).unwrap_or_default())
}

/// What `title` is without its number, and the number. `None` if a person has given it since.
fn made_from<'a>(title: &'a str, from: &str) -> Option<(&'a str, u64)> {
  let (name, number) = numbered(title)?;
  let is_cut = |from: &str| name.strip_suffix('…').is_some_and(|name| from.starts_with(name));
  let is_of = |from: &str| name == from || is_cut(from);
  let is_ours = is_of(from) || numbered(from).is_some_and(|(from, _)| is_of(from));
  is_ours.then_some((name, number))
}

fn numbered(title: &str) -> Option<(&str, u64)> {
  let (name, written) = title.rsplit_once(' ')?;
  let number = written.parse::<u32>().ok()?;
  (number > 1 && number.to_string() == written).then_some((name, number.into()))
}
