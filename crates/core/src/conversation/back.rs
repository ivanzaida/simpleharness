use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use simpleharness_link::chat::{Begun, ChatId, Entry, Message, Outcome, Picture, What};
use simpleharness_link::commands::Command;
use simpleharness_link::scripts::{ScriptEnded, ScriptNews};
use simpleharness_link::turn::{Ended, Helped, HelperNews, Step};
use simpleharness_link::woken::Became;

use super::ChatError;
use super::database::{Ends, ends, insert, json, name_of, picture, raw, sql};
use super::kind::{self, Kind, names_pictures};
use super::turns;
use super::waiting::remove_pictures_without_a_name;
use super::woken::not_read_by_a_stopped_helper;
use crate::worktrees::of_helpers::forget_helpers;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Forgotten {
  /// In milliseconds since 1970, when the first of what is gone was in the chat.
  pub since: u64,
  pub gone: Vec<u32>,
  pub still_there: Vec<u32>,
  pub(crate) last: BTreeMap<u32, (Begun, Option<String>)>,
}

#[derive(Default)]
pub(super) struct Said {
  text: String,
  pictures: Vec<Picture>,
  command: Option<Command>,
}

impl Said {
  /// Empty if none of it is from the person, for it comes into the box where they write.
  pub fn find(look: &Connection, chat: ChatId, number: u64) -> rusqlite::Result<Result<Self, ChatError>> {
    let find = "SELECT entry FROM chat_entries WHERE chat = ? AND number = ?";
    let found = look.query_row(find, [sql(chat), sql(number)], |row| {
      Ok(serde_json::from_str::<Entry>(row.get_ref(0)?.as_str()?).ok())
    });
    Ok(match found.optional()?.flatten() {
      Some(Entry {
        what: What::Said(text),
        pictures,
        planned_by: None,
        command,
        ..
      }) => Ok(Self {
        text,
        pictures,
        command,
      }),
      Some(Entry {
        what: What::Said(_) | What::SentBy { .. } | What::Woken(_),
        ..
      }) => Ok(Self::default()),
      Some(Entry {
        what:
          What::Runs {
            name,
            file,
            text,
            called: None,
            ..
          },
        ..
      }) => Ok(Self {
        text,
        pictures: Vec::new(),
        command: Some(Command::Script { name, file }),
      }),
      Some(Entry {
        what: What::SaidMeanwhile(_) | What::WokenMeanwhile(_),
        ..
      }) => Err(ChatError::SaidMeanwhile),
      _ => Err(ChatError::MessageGone),
    })
  }

  pub fn load(self, look: &Connection, chat: ChatId) -> rusqlite::Result<Message> {
    let images = self.pictures.iter().map(|named| picture(look, chat, &named.name));
    Ok(Message {
      text: self.text,
      images: images.filter_map(Result::transpose).collect::<Result<_, _>>()?,
      command: self.command,
      device: None,
    })
  }
}

pub(super) struct Left {
  pub helpers: Forgotten,
  pub back_to: u64,
  pub ends: Ends,
  pub outcome: Option<Outcome>,
  pub undone_time: Range<u64>,
  pub untold: Vec<(Begun, Became)>,
}

pub(super) fn go_back(
  change: &Transaction,
  chat: ChatId,
  from: u64,
  next_free: u64,
  now: u64,
  put_back: &BTreeSet<String>,
) -> rusqlite::Result<Left> {
  let from = with_what_was_told_first(change, chat, from)?;
  turns::go_back(change, chat, from, put_back)?;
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
  gone.forget_sessions(change, chat, next_free)?;
  remove_pictures_without_a_name(change, chat, std::mem::take(&mut gone.pictures))?;

  let mut ends = ends(change, chat)?;
  let back_to = ends.newest;
  let outcome = put_back_in_list(change, chat)?;
  let open = staying.iter().filter(|(_, helper)| helper.is_open);
  let helpers = open.map(|(helper, _)| {
    let what = HelperNews::Ended(Ended::Stopped);
    What::Helped(Helped { helper: *helper, what })
  });
  // A command that has begun before this has lost its end.
  let runs = gone.runs.iter().filter(|run| **run < from).map(|run| What::OfScript {
    run: *run,
    what: ScriptNews::Ended(ScriptEnded::Stopped),
  });
  for (what, number) in helpers.chain(runs).zip(next_free..) {
    let ended = Entry {
      thinking_since: None,
      number,
      at: now,
      what,
      pictures: Vec::new(),
      planned_by: None,
      was_planned: false,
      command: None,
      device: None,
    };
    insert(change, chat, &ended)?;
    ends = Ends {
      last: number,
      newest: number,
    };
  }
  let undone_since = if gone.at == 0 { now } else { gone.at };
  let (undone_time, untold) = (undone_since..now + 1, gone.told);
  let (still_there, gone): (_, Vec<_>) = gone.helpers.iter().partition(|helper| staying.contains_key(helper));
  forget_helpers(change, chat, &json(&gone)?)?;
  let last = staying
    .into_iter()
    .filter_map(|(number, helper)| Some((number, helper.last?)))
    .collect();
  Ok(Left {
    helpers: Forgotten {
      since: undone_time.start,
      gone,
      still_there,
      last,
    },
    back_to,
    ends,
    outcome,
    undone_time,
    untold,
  })
}

/// Together with a message an agent was told of commands, and nobody has been told that once the message is gone.
fn with_what_was_told_first(look: &Connection, chat: ChatId, from: u64) -> rusqlite::Result<u64> {
  let before = "SELECT number, entry FROM chat_entries WHERE chat = ? AND number < ? ORDER BY number DESC LIMIT 1";
  let before = look.query_row(before, [sql(chat), sql(from)], |row| {
    let is_told = Kind::of(row.get_ref(1)?.as_str()?) == Kind::Woken;
    Ok(is_told.then_some(row.get::<_, i64>(0)?.unsigned_abs()))
  });
  Ok(before.optional()?.flatten().unwrap_or(from))
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Agent {
  name: String,
  account: String,
}

#[derive(Default)]
struct Gone {
  from: u64,
  at: u64,
  by: Option<Begun>,
  told: Vec<(Begun, Became)>,
  agents: BTreeSet<Agent>,
  sessions: Vec<String>,
  helpers: BTreeSet<u32>,
  runs: BTreeSet<u64>,
  pictures: BTreeSet<String>,
}

impl Gone {
  fn behind(look: &Connection, chat: ChatId, from: u64) -> rusqlite::Result<Self> {
    let mut gone = Self {
      from,
      ..Self::default()
    };
    let mut told_first = Vec::new();
    raw(look, chat, from.saturating_sub(1), |_, entry| {
      let kind = Kind::of(entry);
      match kind {
        Kind::Helped(helper, _) => _ = gone.helpers.insert(helper),
        Kind::OfScript { run, .. } => _ = gone.runs.insert(run),
        _ => {}
      }
      let tells = matches!(
        kind,
        Kind::Begun
          | Kind::Session
          | Kind::Woken
          | Kind::WokenMeanwhile
          | Kind::Helped(_, kind::Helped::Session | kind::Helped::Woken | kind::Helped::Read)
      );
      if (tells || gone.at == 0 || names_pictures(entry))
        && let Ok(Entry { at, what, pictures, .. }) = serde_json::from_str(entry)
      {
        // One that has waited has the time at which it was sent, and what began while it waited stays.
        if gone.at == 0 && !matches!(what, What::Said(_) | What::SentBy { .. } | What::SaidMeanwhile(_)) {
          gone.at = at;
        }
        gone.pictures.extend(pictures.into_iter().map(|picture| picture.name));
        match what {
          What::Begun(by) => {
            told_first.drain(..).for_each(|of| gone.told.push((by.clone(), of)));
            gone.by = Some(by.clone());
            let Begun {
              agent: name, account, ..
            } = by;
            gone.agents.insert(Agent { name, account });
          }
          What::Woken(all) => told_first.extend(all),
          What::WokenMeanwhile(all) => gone.is_untold_again(all),
          What::Helped(Helped {
            what: HelperNews::Woken(all),
            ..
          }) => gone.is_untold_again(all.into_iter().map(Into::into)),
          What::Helped(Helped {
            what: HelperNews::Read(all),
            ..
          }) => gone.is_untold_again(all.into_iter().map(not_read_by_a_stopped_helper)),
          what => gone.sessions.extend(session(what)),
        }
      }
      true
    })?;
    Ok(gone)
  }

  fn is_untold_again(&mut self, all: impl IntoIterator<Item = Became>) {
    if let Some(by) = &self.by {
      self.told.extend(all.into_iter().map(|of| (by.clone(), of)));
    }
  }

  /// Also of an agent that never answered: its program can have kept what it was told.
  fn forget_sessions(&mut self, change: &Transaction, chat: ChatId, next_free: u64) -> rusqlite::Result<()> {
    for Agent { name, account } in &self.agents {
      let find = "SELECT session FROM chat_sessions WHERE chat = ? AND agent = ? AND account = ?";
      let session = change.query_row(find, params![sql(chat), name, account], |row| row.get(0));
      self.sessions.extend(session.optional()?.flatten());
      // If it had lost it before, that is still where it was.
      let forget = "UPDATE chat_sessions SET session = NULL, turn = iif(session IS NULL AND turn < ?, turn, ?)
                    WHERE chat = ? AND agent = ? AND account = ?";
      change.execute(
        forget,
        params![sql(self.from), sql(next_free), sql(chat), name, account],
      )?;
    }
    self.sessions.iter().try_for_each(|session| forget(change, session))
  }
}

#[derive(Default)]
struct Staying {
  last: Option<(Begun, Option<String>)>,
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
        kind::Helped::Begun => {
          helper.is_open = true;
          if let Ok(Entry {
            what:
              What::Helped(Helped {
                what: HelperNews::Begun { by, terms, .. },
                ..
              }),
            ..
          }) = serde_json::from_str::<Entry>(entry)
          {
            helper.last = Some((by, terms.account_name));
          }
        }
        kind::Helped::Ended => helper.is_open = false,
        kind::Helped::Session => {
          let session = serde_json::from_str::<Entry>(entry)
            .ok()
            .and_then(|entry| session(entry.what));
          helper.sessions.extend(session.map(|session| (number, session)));
        }
        kind::Helped::Woken | kind::Helped::Read | kind::Helped::Other => {}
      }
    }
    number < before
  })?;
  Ok(staying)
}

fn put_back_in_list(change: &Transaction, chat: ChatId) -> rusqlite::Result<Option<Outcome>> {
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
      at = at.max(Some(entry.at));
      if let What::Ended(ended) = &entry.what {
        outcome = Some(Outcome::from(ended));
      }
    }
  }
  let put_back = "UPDATE chats SET changed = coalesce(?, begun), ended = ?, open = NULL WHERE id = ?";
  change.execute(put_back, params![at.map(sql), outcome.map(name_of), sql(chat)])?;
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
