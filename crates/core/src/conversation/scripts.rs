use std::collections::BTreeSet;

use rusqlite::{Connection, OptionalExtension, Transaction};
use simpleharness_link::changes::Edited;
use simpleharness_link::chat::{Begun, ChatId, Entry, Message, What};
use simpleharness_link::commands::Whose;
use simpleharness_link::messages::Refusal;
use simpleharness_link::scripts::{Script, ScriptEnded, ScriptNews};
use simpleharness_link::turn::{Ended, Failure, Step, take_back};

use super::alone::Reason;
use super::database::{raw, sql};
use super::kind::Kind;
use super::memory::Cover;
use super::shared::{Asker, New, Shared, State};
use super::waiting::Fate;
use super::{Answerer, Chat, ChatError};

/// More would only wait, for they run one after the other.
pub(super) const MOST: usize = 10;
const MOST_OF_A_REPLY: usize = 1024 * 1024;
/// So that no secret is cut in two before it is hidden.
const BEHIND_A_REPLY: usize = 64 * 1024;

pub(super) type Runs = BTreeSet<u64>;

pub enum Sent {
  Began(u64),
  Waits(u64),
}

#[derive(Debug)]
pub enum NotAnswered {
  /// The person has taken it out, or a stop has held it back.
  NotSent(Option<Refusal>),
  Chat(ChatError),
}

impl From<ChatError> for NotAnswered {
  fn from(error: ChatError) -> Self {
    Self::Chat(error)
  }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TurnReply {
  pub by: Begun,
  /// What was said after its last call, or before that if it ended with one.
  pub text: String,
  pub ended: Ended,
}

impl TurnReply {
  pub(crate) fn covered(self, cover: &Cover) -> Self {
    let mut text = cover(self.text);
    text.truncate(text.floor_char_boundary(MOST_OF_A_REPLY));
    let ended = match self.ended {
      Ended::Failed(failure) => Ended::Failed(Failure {
        told: failure.told.each(&|text| cover(text.to_owned())),
        ..failure
      }),
      ended => ended,
    };
    Self { text, ended, ..self }
  }
}

impl State {
  pub fn ends_run(&mut self, run: u64, how: ScriptEnded) {
    if !self.runs.contains(&run) {
      return;
    }
    self.withdraw_all_of(Asker::Run(run));
    if self.queue.let_go_of_run(run) {
      self.save_queue();
      self.follow();
    }
    let what = ScriptNews::Ended(how);
    self.append(What::OfScript { run, what }.into());
  }
}

pub(crate) struct Wrote {
  pub command: String,
  pub reads: Vec<String>,
}

impl Chat {
  pub(crate) async fn command_that_wrote(&self, entry: u64) -> Result<Option<Wrote>, ChatError> {
    self.shared.all_saved().await;
    let chat = self.shared.chat;
    let read = self.shared.store.read(move |look| {
      let mut find = look.prepare_cached("SELECT entry FROM chat_entries WHERE chat = ? AND number = ?")?;
      let mut entry_of = |number: u64| {
        let found = find.query_row([sql(chat), sql(number)], |row| {
          Ok(serde_json::from_str::<Entry>(row.get_ref(0)?.as_str()?).ok())
        });
        Ok::<_, rusqlite::Error>(found.optional()?.flatten().map(|entry| entry.what))
      };
      let Some(What::OfScript {
        run,
        what: ScriptNews::ShowsMarkdown { reads, .. },
      }) = entry_of(entry)?
      else {
        return Ok(None);
      };
      Ok(match entry_of(run)? {
        Some(What::Runs { name, .. }) => Some(Wrote { command: name, reads }),
        _ => None,
      })
    });
    Ok(read.await?)
  }

  pub fn begins_run(&self, name: String, whose: Whose, file: String, text: String) -> Result<Script, ChatError> {
    self.starts_script(name, whose, file, text, None)
  }

  pub(crate) fn starts_script(
    &self,
    name: String,
    whose: Whose,
    file: String,
    text: String,
    called: Option<simpleharness_link::scripts::Called>,
  ) -> Result<Script, ChatError> {
    let run = self.shared.change(|state| {
      state.can_be_saved()?;
      if state.goes_back {
        return Err(ChatError::Working);
      }
      if state.runs.len() >= MOST {
        return Err(ChatError::TooManyRuns);
      }
      if called.is_none() {
        state.hears_the_person();
      }
      let what = What::Runs {
        called,
        name: name.clone(),
        whose: whose.clone(),
        file,
        text,
      };
      Ok(state.append(what.into()))
    })?;
    Ok(Script { run, name, whose })
  }

  /// Or cannot be.
  pub async fn run_is_saved(&self, run: u64) {
    let _ = self.shared.saved(run).await;
  }

  pub fn of_run(&self, run: u64, what: ScriptNews) {
    self.shared.change(|state| {
      if state.runs.contains(&run) {
        state.append(What::OfScript { run, what }.into());
      }
    });
  }

  pub fn ends_run(&self, run: u64, how: ScriptEnded) {
    self.shared.change(|state| state.ends_run(run, how));
  }

  /// `None` if somebody works now, so that it has to [wait](Self::wait_for_run).
  pub async fn say_for_run(&self, script: Script, message: Message, by: Answerer) -> Result<Option<Sent>, ChatError> {
    let said = New::sent_by(script, message);
    match self.begin(Some(said), None, by, Reason::Script).await {
      Ok(begun) => Ok(Some(Sent::Began(begun))),
      Err(ChatError::Working) => Ok(None),
      Err(error) => Err(error),
    }
  }

  /// `None` if nobody works any more.
  pub async fn wait_for_run(&self, script: Script, message: Message, by: Begun) -> Result<Option<Sent>, ChatError> {
    let waits = self.shared.wait(message, by, None, Some(script), false).await?;
    Ok(waits.map(Sent::Waits))
  }

  pub async fn answer_to(&self, sent: Sent) -> Result<TurnReply, NotAnswered> {
    let begun = match sent {
      Sent::Began(begun) => begun,
      Sent::Waits(waiting) => {
        let fate = |state: &mut State| match state.queue.fate(waiting) {
          _ if state.gone => Some(Err(ChatError::Gone.into())),
          Fate::Waits => None,
          // Both were written in one go.
          Fate::Entered(entry) => Some(Ok(entry + 1)),
          Fate::Held(why) => Some(Err(NotAnswered::NotSent(why))),
        };
        self.shared.until(fate).await?
      }
    };
    let over = |state: &mut State| {
      let works = state.turn.as_ref().is_some_and(|turn| turn.begun == begun);
      (state.gone || !works).then_some(state.ended)
    };
    let ended = self.shared.until(over).await;
    self.shared.saved(ended).await?;
    let reply = self.shared.reply(Some(begun)).await?;
    reply.ok_or(NotAnswered::Chat(ChatError::ReplyGone))
  }

  pub async fn last_reply(&self) -> Result<Option<TurnReply>, ChatError> {
    self.shared.all_saved().await;
    self.shared.reply(None).await
  }

  pub fn changed_by_now(&self) -> Vec<Edited> {
    self.shared.state().files.shown()
  }
}

impl Shared {
  async fn reply(&self, begun: Option<u64>) -> Result<Option<TurnReply>, ChatError> {
    let chat = self.chat;
    let read = self.store.read(move |look| {
      let begun = match begun {
        Some(begun) => Some(begun),
        None => last_that_is_over(look, chat)?,
      };
      begun.map_or(Ok(None), |begun| reply(look, chat, begun))
    });
    Ok(read.await?)
  }
}

fn last_that_is_over(look: &Connection, chat: ChatId) -> rusqlite::Result<Option<u64>> {
  let mut backwards = look.prepare("SELECT number, entry FROM chat_entries WHERE chat = ? ORDER BY number DESC")?;
  let mut rows = backwards.query([sql(chat)])?;
  let mut is_over = false;
  while let Some(row) = rows.next()? {
    match Kind::of(row.get_ref(1)?.as_str()?) {
      Kind::Ended => is_over = true,
      Kind::Begun if is_over => return row.get::<_, i64>(0).map(|number| Some(number.unsigned_abs())),
      _ => {}
    }
  }
  Ok(None)
}

fn reply(look: &Connection, chat: ChatId, begun: u64) -> rusqlite::Result<Option<TurnReply>> {
  let (mut by, mut text, mut before, mut ended) = (None, String::new(), String::new(), None);
  raw(look, chat, begun.saturating_sub(1), |_, entry| {
    let Ok(Entry { what, .. }) = serde_json::from_str(entry) else {
      return true;
    };
    match what {
      What::Begun(begun) if by.is_none() => by = Some(begun),
      What::Step(Step::Text(piece)) if text.len() < MOST_OF_A_REPLY + BEHIND_A_REPLY => text.push_str(&piece),
      What::Step(Step::TakenBack(mut bytes)) => take_back(&mut text, &mut bytes),
      What::Step(Step::ToolCall(_)) if !text.trim().is_empty() => before = std::mem::take(&mut text),
      What::Ended(how) => ended = Some(how),
      _ => {}
    }
    ended.is_none()
  })?;
  let text = if text.trim().is_empty() { before } else { text };
  Ok(by.zip(ended).map(|(by, ended)| TurnReply {
    by,
    text: text.trim().to_owned(),
    ended,
  }))
}

/// Nobody is there any more who would hear the answers.
pub(super) fn forget_what_waits(change: &Transaction) -> rusqlite::Result<()> {
  let forget = "DELETE FROM chat_waiting WHERE message ->> '$.script' IS NOT NULL";
  change.execute(forget, []).map(drop)
}
