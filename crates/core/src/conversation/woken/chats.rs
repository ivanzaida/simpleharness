use std::collections::HashMap;

use rusqlite::Connection;
use simpleharness_link::chat::{Begun, ChatId, Entry, What};
use simpleharness_link::mail::Mail;
use simpleharness_link::woken::Became;

use super::super::database::sql;
use super::super::kind::Kind;
use super::super::{Chat, ChatError, Chats};
use super::Slot;

/// An entry can stand far behind the other ones of its kind, in a chat of thousands.
const MOST_LOOKED_AT: usize = 2000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Taken {
  AfterStep,
  Begins,
  /// The person has stopped the chat, or enough turns have begun there without them.
  UntilAWord,
}

#[derive(Default)]
pub(crate) struct LastOf {
  pub by: Option<Begun>,
  pub asked: Option<String>,
}

pub(super) fn is_from_another(of: &Became) -> bool {
  of.mail()
    .is_some_and(|mail| mail.from.chat().is_some() && mail.unread.is_none())
}

fn is_it<'a>(mail: &'a Mail) -> impl Fn(&Slot) -> bool + 'a {
  move |slot| {
    let of = &slot.note.of;
    let same = |its: &Mail| (&its.from, &its.written_by) == (&mail.from, &mail.written_by);
    is_from_another(of) && of.mail().is_some_and(same)
  }
}

impl Chat {
  /// `None` if nobody has worked here yet.
  pub(crate) async fn last_agent(&self) -> Result<Option<Begun>, ChatError> {
    if let Some(by) = self.at_work() {
      return Ok(Some(by));
    }
    Ok(self.who_wrote(i64::MAX as u64, None).await?.map(|(by, _)| by))
  }

  pub(crate) fn at_work(&self) -> Option<Begun> {
    self.shared.state().turn.as_ref().map(|turn| turn.by.clone())
  }

  /// Comes back when it is saved.
  pub(crate) async fn hears_of(&self, by: Begun, of: Became) {
    self.shared.change(|state| {
      let by = state.turn.as_ref().map(|turn| turn.by.clone()).unwrap_or(by);
      state.hears_of(by, of);
    });
    self.shared.queue_saved().await;
  }

  pub(crate) fn unread_from_others(&self, untold: Option<u64>) -> Vec<Mail> {
    let state = self.shared.state();
    let unread = state.news.slots.iter().filter(|slot| slot.given.is_none());
    let unread = unread.filter(|slot| untold.is_none_or(|untold| slot.number == untold));
    let unread = unread.filter(|slot| is_from_another(&slot.note.of));
    let mail = unread.filter_map(|slot| slot.note.of.mail());
    mail.filter(|mail| !mail.is_task).cloned().collect()
  }

  /// It is with the chat again that has written it.
  pub(crate) fn is_back(&self, mail: &Mail) {
    self.shared.change(|state| {
      if !state.news.take(is_it(mail)).is_empty() {
        state.changed_news();
      }
    });
  }

  pub(crate) fn has_taken(&self, mail: &Mail) -> Taken {
    let state = self.shared.state();
    let is_it = is_it(mail);
    let slot = state.news.slots.iter().find(|slot| is_it(slot));
    match slot {
      _ if state.turn.is_some() => Taken::AfterStep,
      Some(slot) if state.held(slot).is_some() => Taken::UntilAWord,
      _ => Taken::Begins,
    }
  }
}

impl Chats {
  pub(crate) async fn last_of(&self, chats: Vec<ChatId>) -> Result<HashMap<ChatId, LastOf>, ChatError> {
    let find = move |look: &Connection| {
      let last = chats.iter().map(|chat| Ok((*chat, last_of(look, *chat)?)));
      last.collect::<rusqlite::Result<HashMap<_, _>>>()
    };
    Ok(self.store.read(find).await?)
  }
}

fn last_of(look: &Connection, chat: ChatId) -> rusqlite::Result<LastOf> {
  let mut last = LastOf::default();
  let mut find = look.prepare_cached("SELECT entry FROM chat_entries WHERE chat = ? ORDER BY number DESC LIMIT ?")?;
  let mut rows = find.query([sql(chat), MOST_LOOKED_AT as i64])?;
  while let Some(row) = rows.next()?
    && (last.by.is_none() || last.asked.is_none())
  {
    let entry = row.get_ref(0)?.as_str()?;
    if !matches!(Kind::of(entry), Kind::Begun | Kind::Said | Kind::Woken) {
      continue;
    }
    match serde_json::from_str::<Entry>(entry).map(|entry| entry.what) {
      Ok(What::Begun(by)) => last.by = last.by.or(Some(by)),
      Ok(What::Said(text)) => last.asked = last.asked.or(Some(text)),
      Ok(What::Woken(all)) => {
        let task = all.iter().filter_map(Became::mail).find(|mail| mail.is_task);
        last.asked = last.asked.or(task.map(|mail| mail.text.clone()));
      }
      _ => {}
    }
  }
  Ok(last)
}

/// A crash can come between the two chats when an unread message goes back.
pub(crate) fn nothing_is_in_two_chats(change: &rusqlite::Transaction) -> rusqlite::Result<()> {
  change.execute(
    "DELETE FROM chat_untold AS there
     WHERE json_extract(news, '$.of.from.chat.chat') IS NOT NULL AND EXISTS (
       SELECT 1 FROM chat_untold AS back
       WHERE back.chat = json_extract(there.news, '$.of.from.chat.chat')
         AND json_extract(back.news, '$.of.to.chat.chat') = there.chat
         AND json_extract(back.news, '$.of.written_by') = json_extract(there.news, '$.of.written_by')
         AND json_extract(back.news, '$.of.unread') IS NOT NULL
     )",
    [],
  )?;
  Ok(())
}
