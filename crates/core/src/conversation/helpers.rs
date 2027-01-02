use std::collections::BTreeSet;
use std::sync::{Arc, Weak};

use rusqlite::{Transaction, params};
use simpleharness_link::chat::{Begun, ChatId, Entry, Outcome, What};
use simpleharness_link::helper::{OfHelper, Terms};
use simpleharness_link::turn::{Ended, Helped, HelperNews};
use simpleharness_link::woken::Became;
use simpleharness_link::worktree::Names;

use super::database::{json, raw, sql};
use super::history::History;
use super::kind::{self, Kind};
use super::memory::Cover;
use super::shared::{Shared, State};
use super::woken::{self, MailOfHelper};
use super::{Chat, ChatError, Chats};
use crate::agent::{Mail, Part};
use crate::helpers::Staff;
use crate::helpers::models::{Binding, Labels};
use crate::settings::Settings;
use crate::worktrees::of_helpers;

pub(crate) const LABELS: &str = "
  CREATE TABLE helper_labels (
    chat INTEGER NOT NULL REFERENCES chats ON DELETE CASCADE,
    scope TEXT NOT NULL,
    name TEXT NOT NULL,
    owner TEXT NOT NULL,
    PRIMARY KEY (chat, scope, name)
  ) STRICT;
";

impl Chats {
  pub(crate) async fn helper_labels(
    &self,
    chat: ChatId,
    past: Labels,
    settings: Arc<Settings>,
  ) -> Result<Labels, ChatError> {
    let update = move |change: &Transaction| {
      let mut read = change.prepare("SELECT scope, name, owner FROM helper_labels WHERE chat = ? ORDER BY rowid")?;
      let rows = read.query_map([sql(chat)], |row| {
        Ok(Binding {
          scope: row.get(0)?,
          name: row.get(1)?,
          owner: row.get(2)?,
        })
      })?;
      let mut labels = Labels {
        bindings: rows.collect::<rusqlite::Result<_>>()?,
      };
      let saved = labels.bindings.len();
      // Older chats only kept the names on the turns of their helpers.
      if saved == 0 {
        labels = past;
      }
      labels.include(&settings.accounts);
      for row in &labels.bindings[saved..] {
        change.execute(
          "INSERT INTO helper_labels VALUES (?, ?, ?, ?)",
          params![sql(chat), row.scope, row.name, row.owner],
        )?;
      }
      Ok(labels)
    };
    Ok(self.store.write(update).await?)
  }
}

/// As it is in the chat, with its secrets.
pub(crate) struct PastOfHelper {
  pub task: String,
  again: Again,
  own: Vec<Entry>,
  last: usize,
}

pub(crate) struct Again {
  pub helper: u32,
  pub agent: String,
  pub account: String,
  /// Its own conversation has all but the end of what it did last.
  pub has_its_own: bool,
  pub keeps_what_was_cut_off: bool,
  pub message: Option<String>,
}

#[derive(Clone)]
pub(crate) struct MailOfHelpers(Weak<Shared>);

impl MailOfHelpers {
  pub fn of(&self, helper: u32, staff: Weak<dyn Staff>) -> Mail {
    let chat = self.0.clone();
    Mail::new(MailOfHelper { chat, staff, helper })
  }

  pub(super) fn chat(&self) -> &Weak<Shared> {
    &self.0
  }

  pub fn works_for(&self, agent: &str) -> Option<Begun> {
    let chat = self.0.upgrade()?;
    let state = chat.state();
    let turn = state.turn.as_ref().filter(|turn| turn.by.agent == agent);
    turn.map(|turn| turn.by.clone())
  }

  /// Not with the news of its beginning: the chat can be busy with something else when the helper uses its first tool.
  pub fn begins(&self, helper: u32, works_for: Begun) {
    if let Some(chat) = self.0.upgrade() {
      let mut state = chat.state();
      if !state.gone {
        state.helpers_work_for.insert(helper, works_for);
      }
    }
  }

  pub async fn knows_secrets(&self) {
    if let Some(chat) = self.0.upgrade() {
      chat.knows_secrets().await;
    }
  }

  /// Also if the turn is over by now.
  pub fn is_stopped(&self) -> bool {
    self.0.upgrade().is_some_and(|chat| chat.state().was_stopped())
  }

  pub fn is_quiet(&self) -> bool {
    self.0.upgrade().is_some_and(|chat| {
      let state = chat.state();
      state.was_stopped() || state.news.is_quiet
    })
  }

  pub fn is_about_to_end(&self, helper: u32) {
    if let Some(chat) = self.0.upgrade() {
      let mut state = chat.state();
      if !state.gone {
        state.ends_on_their_way.insert(helper);
      }
    }
  }

  pub async fn has_heard_the_end(&self, helper: u32) {
    if let Some(chat) = self.0.upgrade() {
      chat
        .until(|state| (!state.ends_on_their_way.contains(&helper)).then_some(()))
        .await;
    }
  }

  pub fn is_asking(&self, helper: u32) -> bool {
    self.0.upgrade().is_some_and(|chat| chat.state().is_asking(helper))
  }

  /// It is told together with the end of the helper, which has to come after this: else a crash between the two would lose it.
  pub fn leaves(&self, to: Begun, of: OfHelper) {
    if let Some(chat) = self.0.upgrade() {
      chat.change(|state| state.leaves(to, of));
    }
  }

  pub async fn past(&self, again: Again) -> Result<PastOfHelper, ChatError> {
    let chat = self.0.upgrade().ok_or(ChatError::Gone)?;
    chat.all_saved().await;
    let id = chat.chat;
    let read = chat.store.read(move |look| {
      let mut own = Vec::new();
      raw(look, id, 0, |_, entry| {
        if let Kind::Helped(helper, _) = Kind::of(entry)
          && helper == again.helper
          && let Ok(entry) = serde_json::from_str::<Entry>(entry)
        {
          own.push(entry);
        }
        true
      })?;
      Ok(again.past(own))
    });
    read.await?.ok_or(ChatError::MessageGone)
  }
}

impl Again {
  fn past(self, own: Vec<Entry>) -> Option<PastOfHelper> {
    let begins = |entry: &Entry| {
      let What::Helped(Helped {
        what: HelperNews::Begun { task, .. },
        ..
      }) = &entry.what
      else {
        return None;
      };
      Some(task.clone())
    };
    let last = own.iter().rposition(|entry| begins(entry).is_some())?;
    let task = begins(&own[last])?;
    Some(PastOfHelper {
      task,
      again: self,
      own,
      last,
    })
  }
}

impl PastOfHelper {
  /// As if the helper had a chat of its own, in which each task is a message.
  pub fn told(self, cover: Cover) -> Vec<Part> {
    let Self { again, own, last, .. } = self;
    let (number, at) = (own[last].number, own[last].at);
    let from = if again.has_its_own { last + 1 } else { 0 };
    let known = again.has_its_own.then_some(number);
    let mut history = History::of(&again.agent, &again.account, known, 0, again.keeps_what_was_cut_off);
    history.covers(cover);
    let mut add = |number, at, what| {
      history.add(Entry {
        thinking_since: None,
        number,
        at,
        what,
        pictures: Vec::new(),
        planned_by: None,
        was_planned: false,
        command: None,
        device: None,
      });
    };
    for Entry { number, at, what, .. } in own.into_iter().skip(from) {
      let What::Helped(Helped { what, .. }) = what else {
        continue;
      };
      match what {
        HelperNews::Begun { by, task, .. } => {
          add(number, at, What::Said(task));
          add(number, at, What::Begun(by));
        }
        HelperNews::Step(step) => add(number, at, What::Step(step)),
        HelperNews::Woken(all) => add(
          number,
          at,
          What::WokenMeanwhile(all.into_iter().map(Into::into).collect()),
        ),
        HelperNews::Read(all) => add(
          number,
          at,
          What::WokenMeanwhile(all.into_iter().map(Into::into).collect()),
        ),
        HelperNews::Ended(ended) => add(number, at, What::Ended(ended)),
        HelperNews::Stage(_) | HelperNews::StoppedBy(_) => {}
      }
    }
    if let Some(message) = again.message {
      add(number, at, What::Said(message));
    }
    history.is_of_a_helper();
    let parts = history.told().into_iter().map(|part| Part {
      text: part.text,
      // Only the messages of a person have some.
      images: Vec::new(),
      is_earlier: part.is_earlier,
      is_from_app: part.is_from_app,
    });
    parts.collect()
  }
}

impl State {
  fn was_stopped(&self) -> bool {
    match &self.turn {
      Some(turn) => turn.stop.is_cancelled(),
      None => self.outcome == Some(Outcome::Stopped),
    }
  }

  fn leaves(&mut self, to: Begun, of: OfHelper) {
    self.left_by_helpers.insert(of.helper, (to, of));
  }

  pub fn hears_what_is_left_by(&mut self, helper: u32) {
    if let Some((to, of)) = self.left_by_helpers.remove(&helper) {
      self.hears_of(to, of.into());
    }
  }
}

impl Chat {
  pub(crate) async fn who_wrote(
    &self,
    entry: u64,
    helper: Option<u32>,
  ) -> Result<Option<(Begun, Option<Terms>)>, ChatError> {
    let wanted = match helper {
      Some(helper) => Kind::Helped(helper, kind::Helped::Begun),
      None => Kind::Begun,
    };
    Ok(match self.last_begun(entry as i64, wanted).await? {
      Some(What::Begun(by)) => Some((by, None)),
      Some(What::Helped(Helped {
        what: HelperNews::Begun { by, terms, .. },
        ..
      })) => Some((by, Some(*terms))),
      _ => None,
    })
  }

  pub(crate) async fn name_of_helper(&self, helper: u32) -> Result<Option<String>, ChatError> {
    let wanted = Kind::Helped(helper, kind::Helped::Begun);
    Ok(match self.last_begun(i64::MAX, wanted).await? {
      Some(What::Helped(Helped {
        what: HelperNews::Begun { name, .. },
        ..
      })) => Some(name),
      _ => None,
    })
  }

  async fn last_begun(&self, up_to: i64, wanted: Kind) -> Result<Option<What>, ChatError> {
    self.shared.all_saved().await;
    let chat = self.shared.chat as i64;
    let read = self.shared.store.read(move |look| {
      let mut begun = look.prepare(
        r#"SELECT entry FROM chat_entries WHERE chat = ? AND number <= ? AND entry LIKE '%"what":{"begun":%'
           ORDER BY number DESC"#,
      )?;
      let mut rows = begun.query([chat, up_to])?;
      while let Some(row) = rows.next()? {
        let entry = row.get_ref(0)?.as_str()?;
        if Kind::of(entry) == wanted {
          return Ok(serde_json::from_str::<Entry>(entry).ok());
        }
      }
      Ok(None)
    });
    Ok(read.await?.map(|entry| entry.what))
  }

  pub(crate) fn mail_of_helpers(&self) -> MailOfHelpers {
    MailOfHelpers(Arc::downgrade(&self.shared))
  }

  pub(crate) fn cut_off_helpers(&self) -> Vec<OfHelper> {
    let state = self.shared.state();
    let untold = state.untold().into_iter();
    let helpers = untold.filter_map(|untold| match untold.of {
      Became::Helper(of) if of.ended == Ended::Interrupted && of.left.is_none() => Some(*of),
      _ => None,
    });
    helpers.collect()
  }

  pub(crate) fn has_looked_at(&self, helper: OfHelper) {
    self.shared.change(|state| state.knows_what_is_left(helper));
  }
}

pub(super) struct Open {
  pub last_heard: u64,
  told: Option<(Begun, Box<OfHelper>)>,
}

impl Open {
  pub fn begins(at: u64, helper: u32, what: HelperNews) -> Self {
    let HelperNews::Begun {
      by, name, call, terms, ..
    } = what
    else {
      return Self {
        last_heard: at,
        told: None,
      };
    };
    let terms = *terms;
    let told = terms.works_for.map(|to| {
      let of = OfHelper {
        account_name: terms.account_name,
        agent_alias: terms.agent_alias,
        accounts: Vec::new(),
        free: None,
        helper,
        name,
        by,
        call,
        begun: at,
        at,
        worked: None,
        ended: Ended::Interrupted,
        stopped_by: None,
        left: None,
        changed: Names::default(),
        may_have_changed_more: true,
        said: String::new(),
      };
      (to, of.into())
    });
    Self { last_heard: at, told }
  }

  pub fn leave(self, change: &Transaction, chat: ChatId, number: u64) -> rusqlite::Result<()> {
    let Some((to, mut of)) = self.told else {
      return Ok(());
    };
    of.at = self.last_heard;
    woken::leave(change, chat, number, to, Became::Helper(of))
  }
}

/// Those that a copy of the chat has got share theirs with the ones that they come from.
pub(super) fn copy_worktrees(change: &Transaction, old: ChatId, new: ChatId) -> rusqlite::Result<()> {
  change.execute(
    "INSERT INTO helper_labels SELECT ?, scope, name, owner FROM helper_labels WHERE chat = ? ORDER BY rowid",
    params![sql(new), sql(old)],
  )?;
  let mut helpers = BTreeSet::new();
  raw(change, new, 0, |_, entry| {
    if let Kind::Helped(helper, kind::Helped::Begun) = Kind::of(entry) {
      helpers.insert(helper);
    }
    true
  })?;
  of_helpers::copy(change, old, new, &json(&helpers)?)
}
