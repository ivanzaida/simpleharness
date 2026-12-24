use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use simpleharness_link::chat::{ChatId, Entry, Message, Outcome, Picture, What};
use simpleharness_link::turn::{Ended, Helped, HelperNews, Step};

use super::database::{ends, insert, name_of, picture, raw, sql};
use super::kind::{self, Kind, names_pictures};

/// Those who have worked on something that is no longer in the chat.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Forgotten {
  pub gone: Vec<u32>,
  /// They have worked before that as well, but no longer know anything of it.
  pub anew: Vec<u32>,
}

pub(super) struct Said {
  text: String,
  pictures: Vec<Picture>,
}

impl Said {
  /// `None` if the number is not that of a message.
  pub fn find(look: &Connection, chat: ChatId, number: u64) -> rusqlite::Result<Option<Self>> {
    let find = "SELECT entry FROM chat_entries WHERE chat = ? AND number = ?";
    let found = look.query_row(find, [sql(chat), sql(number)], |row| {
      Ok(serde_json::from_str::<Entry>(row.get_ref(0)?.as_str()?).ok())
    });
    Ok(match found.optional()?.flatten() {
      Some(Entry {
        what: What::Said(text),
        pictures,
        ..
      }) => Some(Self { text, pictures }),
      _ => None,
    })
  }

  pub fn load(self, look: &Connection, chat: ChatId) -> rusqlite::Result<Message> {
    let images = self.pictures.iter().map(|named| picture(look, chat, &named.name));
    Ok(Message {
      text: self.text,
      images: images.filter_map(Result::transpose).collect::<Result<_, _>>()?,
    })
  }
}

pub(super) struct Left {
  pub helpers: Forgotten,
  /// The last number of what stays, as [`Found::newest`] says it.
  ///
  /// [`Found::newest`]: super::database::Found::newest
  pub point: u64,
  pub last: u64,
  pub newest: u64,
  pub outcome: Option<Outcome>,
}

/// Numbers from `next` on are not given yet.
pub(super) fn go_back(change: &Transaction, chat: ChatId, from: u64, next: u64, now: u64) -> rusqlite::Result<Left> {
  let mut gone = Gone::behind(change, chat, from)?;
  let staying = staying(change, chat, from, &gone.helpers)?;
  change.execute(
    "DELETE FROM chat_entries WHERE chat = ? AND number >= ?",
    [sql(chat), sql(from)],
  )?;
  for (number, session) in staying.values().flat_map(|helper| &helper.sessions) {
    // The next runner would find it there and let the helper go on with what it did.
    change.execute(
      "DELETE FROM chat_entries WHERE chat = ? AND number = ?",
      [sql(chat), sql(*number)],
    )?;
    gone.sessions.push(session.clone());
  }
  gone.forget_sessions(change, chat, next)?;
  gone.remove_pictures(change, chat)?;

  let (mut last, point) = ends(change, chat)?;
  let mut newest = point;
  let outcome = settle(change, chat)?;
  let open = staying.iter().filter(|(_, helper)| helper.is_open);
  for ((helper, _), number) in open.zip(next..) {
    let what = HelperNews::Ended(Ended::Stopped);
    let ended = Entry {
      number,
      at: now,
      what: What::Helped(Helped { helper: *helper, what }),
      pictures: Vec::new(),
    };
    insert(change, chat, &ended)?;
    (last, newest) = (number, number);
  }
  let (anew, gone) = gone.helpers.iter().partition(|helper| staying.contains_key(helper));
  Ok(Left {
    helpers: Forgotten { gone, anew },
    point,
    last,
    newest,
    outcome,
  })
}

#[derive(Default)]
struct Gone {
  from: u64,
  /// Each with its account.
  agents: BTreeSet<(String, String)>,
  sessions: Vec<String>,
  helpers: BTreeSet<u32>,
  pictures: BTreeSet<String>,
}

impl Gone {
  fn behind(look: &Connection, chat: ChatId, from: u64) -> rusqlite::Result<Self> {
    let mut gone = Self {
      from,
      ..Self::default()
    };
    raw(look, chat, from.saturating_sub(1), |_, entry| {
      let kind = Kind::of(entry);
      if let Kind::Helped(helper, _) = kind {
        gone.helpers.insert(helper);
      }
      let tells = matches!(
        kind,
        Kind::Begun | Kind::Session | Kind::Helped(_, kind::Helped::Session)
      );
      if (tells || names_pictures(entry))
        && let Ok(Entry { what, pictures, .. }) = serde_json::from_str(entry)
      {
        gone.pictures.extend(pictures.into_iter().map(|picture| picture.name));
        match what {
          What::Begun(begun) => _ = gone.agents.insert((begun.agent, begun.account)),
          what => gone.sessions.extend(session(what)),
        }
      }
      true
    })?;
    Ok(gone)
  }

  /// Also of an agent that never answered: its program can have kept what it was told.
  fn forget_sessions(&mut self, change: &Transaction, chat: ChatId, next: u64) -> rusqlite::Result<()> {
    for (agent, account) in &self.agents {
      let find = "SELECT session FROM chat_sessions WHERE chat = ? AND agent = ? AND account = ?";
      let session = change.query_row(find, params![sql(chat), agent, account], |row| row.get(0));
      self.sessions.extend(session.optional()?.flatten());
      // If it had lost it before, that is still where it was.
      let forget = "UPDATE chat_sessions SET session = NULL, turn = iif(session IS NULL AND turn < ?, turn, ?)
                    WHERE chat = ? AND agent = ? AND account = ?";
      change.execute(forget, params![sql(self.from), sql(next), sql(chat), agent, account])?;
    }
    self.sessions.iter().try_for_each(|session| forget(change, session))
  }

  fn remove_pictures(&mut self, change: &Transaction, chat: ChatId) -> rusqlite::Result<()> {
    if self.pictures.is_empty() {
      return Ok(());
    }
    raw(change, chat, 0, |_, entry| {
      if names_pictures(entry)
        && let Ok(Entry { pictures, .. }) = serde_json::from_str(entry)
      {
        pictures
          .iter()
          .for_each(|picture| _ = self.pictures.remove(&picture.name));
      }
      true
    })?;
    for name in &self.pictures {
      change.execute(
        "DELETE FROM chat_pictures WHERE chat = ? AND name = ?",
        params![sql(chat), name],
      )?;
    }
    Ok(())
  }
}

#[derive(Default)]
struct Staying {
  is_open: bool,
  sessions: Vec<(u64, String)>,
}

fn staying(
  look: &Connection,
  chat: ChatId,
  before: u64,
  helpers: &BTreeSet<u32>,
) -> rusqlite::Result<BTreeMap<u32, Staying>> {
  let mut staying = BTreeMap::<u32, Staying>::new();
  if helpers.is_empty() {
    return Ok(staying);
  }
  raw(look, chat, 0, |number, entry| {
    if number < before
      && let Kind::Helped(helper, news) = Kind::of(entry)
      && helpers.contains(&helper)
    {
      let helper = staying.entry(helper).or_default();
      match news {
        kind::Helped::Begun => helper.is_open = true,
        kind::Helped::Ended => helper.is_open = false,
        kind::Helped::Session => {
          let session = serde_json::from_str::<Entry>(entry)
            .ok()
            .and_then(|entry| session(entry.what));
          helper.sessions.extend(session.map(|session| (number, session)));
        }
        kind::Helped::Other => {}
      }
    }
    number < before
  })?;
  Ok(staying)
}

/// The chat stands in the list as it did when what is the last now was new.
fn settle(change: &Transaction, chat: ChatId) -> rusqlite::Result<Option<Outcome>> {
  let (mut at, mut outcome) = (None, None);
  let mut backwards = change.prepare("SELECT entry FROM chat_entries WHERE chat = ? ORDER BY number DESC")?;
  let mut rows = backwards.query([sql(chat)])?;
  while let Some(row) = rows.next()?
    && outcome.is_none()
  {
    let entry = row.get_ref(0)?.as_str()?;
    if at.is_some() && Kind::of(entry) != Kind::Ended {
      continue;
    }
    if let Ok(entry) = serde_json::from_str::<Entry>(entry) {
      at = at.or(Some(entry.at));
      if let What::Ended(ended) = &entry.what {
        outcome = Some(Outcome::from(ended));
      }
    }
  }
  let settle = "UPDATE chats SET changed = coalesce(?, begun), ended = ?, open = NULL WHERE id = ?";
  change.execute(settle, params![at.map(sql), outcome.map(name_of), sql(chat)])?;
  Ok(outcome)
}

pub(crate) fn session(what: What) -> Option<String> {
  match what {
    What::Step(Step::Session(name))
    | What::Helped(Helped {
      what: HelperNews::Step(Step::Session(name)),
      ..
    }) => Some(name),
    _ => None,
  }
}

/// Ours are numbers, and never given twice. Those of the others are not, and what they keep is theirs.
pub(crate) fn forget(change: &Transaction, session: &str) -> rusqlite::Result<()> {
  if let Ok(session) = session.parse::<i64>() {
    change.execute("DELETE FROM api_session WHERE id = ?", [session])?;
  }
  Ok(())
}
