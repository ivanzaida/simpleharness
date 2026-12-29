//! We ask each agent in the same way: Claude Code 2.1.358 has a `/compact` only if it is started with all of its own commands, and
//! Codex 0.180.0 only in its `app-server`, where it takes no words on what to keep.

use std::sync::Arc;

use futures_util::future::BoxFuture;
use rusqlite::Connection;
use simpleharness_link::chat::{Begun, ChatId, Compacted, Entry, What};
use simpleharness_link::told;
use simpleharness_link::turn::{Failure, FailureKind, Step, take_back};
use tokio_util::sync::CancellationToken;

use super::database::{Session, sql};
use super::keeper::{Begin, Order};
use super::shared::{New, Running, Shared, State};
use super::{Answerer, Chat, ChatError, Reason};
use crate::agent::chat::HEADINGS;
use crate::tools::{ToolAnswer, ToolCall, ToolDefinition, Toolbox};

/// The agent has the summary in every request from then on.
const LONGEST: usize = 64 * 1024;
const MOST_WORDS: usize = 3000;
/// A model that has been told so often that nothing runs now does not write a summary any more.
const MOST_CALLS: u32 = 8;
pub(super) const NOTHING_RUNS: &str =
  "Nothing was done. You are only to write the summary now, and no tool runs for that. Answer with it.";

pub(super) type Forget = Box<dyn FnOnce() + Send + Sync>;

pub(super) struct Compacts {
  pub keep: String,
  pub was_planned: bool,
  pub forget_what_was_read: Forget,
}

impl Compacts {
  pub fn request(&self) -> String {
    let keep = match self.keep.as_str() {
      "" => String::new(),
      keep => format!("This is what the user has said about what to keep:\n\n{keep}\n\n"),
    };
    format!(
      "[This comes from the app that you are in: the user wants this chat summed up for you.]\n\n\
       Write a summary of this whole conversation for yourself, also of what you were told of the chat before you came to it. \
       After that you begin a new conversation with nothing but this summary: what is not in it is lost to you. The user keeps \
       the whole chat, so this is not for them.\n\n\
       Use these headings:\n\n{HEADINGS}\n\n\
       {keep}Use {MOST_WORDS} words at most. If something is not certain, say that. Background tasks go on, so name those that \
       still run, and what for. Answer with the summary alone: do not go on with the work, and do not call a tool, for none runs \
       now."
    )
  }
}

/// It offers the same tools as in a turn: so the request begins as all others did, and the provider still has that.
pub(super) struct NoneRuns {
  pub tools: Arc<dyn Toolbox>,
  pub told: &'static str,
}

impl Toolbox for NoneRuns {
  fn definitions(&self) -> Vec<ToolDefinition> {
    self.tools.definitions()
  }

  fn call<'a>(&'a self, _: &'a str, _: ToolCall) -> BoxFuture<'a, ToolAnswer> {
    Box::pin(async { ToolAnswer::failed(self.told) })
  }
}

pub(super) struct Summary {
  text: String,
  calls: u32,
  /// Not that of the person, who would hold back what waits as well.
  stop: CancellationToken,
}

impl Summary {
  pub fn new(stop: CancellationToken) -> Self {
    Self {
      text: String::new(),
      calls: 0,
      stop,
    }
  }

  pub fn hear(&mut self, step: &Step) {
    match step {
      Step::Text(piece) => self.text.push_str(piece),
      Step::TakenBack(bytes) => take_back(&mut self.text, &mut { *bytes }),
      Step::ToolCall(_) => {
        self.text.clear();
        self.calls += 1;
      }
      _ => {}
    }
    if !self.can_become_one() {
      self.stop.cancel();
    }
  }

  fn can_become_one(&self) -> bool {
    self.calls <= MOST_CALLS && self.text.len() <= LONGEST
  }

  pub fn done(self, agent: &str) -> Compacted {
    let summary = self.text.trim();
    match summary.is_empty() || !self.can_become_one() {
      true => Compacted::Failed(Failure {
        kind: FailureKind::Other,
        told: told!("compact.no_summary", agent),
      }),
      false => Compacted::Done {
        summary: summary.into(),
      },
    }
  }
}

impl State {
  fn compacts(&mut self, by: Answerer, compacts: Compacts) -> (u64, Begin) {
    self.follows = false;
    self.suggestion_goes();
    let (keep, stop) = (compacts.keep.clone(), CancellationToken::new());
    let what = New::from(What::Compacts { by: by.begun(), keep });
    let begun = self.append(what.planned_if(compacts.was_planned));
    self.turn = Some(Running::compacting(begun, &by, stop.clone()));
    let begin = Begin {
      begun,
      by,
      reason: Reason::Person,
      stop,
      compacts: Some(compacts),
    };
    (begun, begin)
  }
}

impl Chat {
  pub async fn can_compact(&self, by: &Begun) -> Result<(), ChatError> {
    self.shared.all_saved().await;
    if self.shared.state().outcome.is_none() {
      return Err(ChatError::NothingToCompact);
    }
    let (chat, by) = (self.id(), by.clone());
    let agent = by.agent.clone();
    let is_compacted = self.shared.store.read(move |look| ends_with_summary(look, chat, &by));
    match is_compacted.await? {
      true => Err(ChatError::CompactedAlready(agent)),
      false => Ok(()),
    }
  }

  pub async fn compact(
    &self,
    keep: String,
    by: Answerer,
    forget_what_was_read: impl FnOnce() + Send + Sync + 'static,
  ) -> Result<(), ChatError> {
    let forget_what_was_read = Box::new(forget_what_was_read);
    let begun = self.shared.change(|state| {
      state.can_begin()?;
      let compacts = Compacts {
        keep,
        was_planned: false,
        forget_what_was_read,
      };
      Ok::<_, ChatError>(self.begin_compacting(state, by, compacts))
    })?;
    let _ = self.shared.saved(begun).await;
    Ok(())
  }

  /// `false` if it is not the next one any more.
  pub async fn send_compact(
    &self,
    waiting: u64,
    by: Answerer,
    forget_what_was_read: impl FnOnce() + Send + Sync + 'static,
  ) -> Result<bool, ChatError> {
    let forget_what_was_read = Box::new(forget_what_was_read);
    let begun = self.shared.change(|state| {
      if state.turn.is_some() || state.goes_back {
        return Err(ChatError::Working);
      }
      state.can_be_saved()?;
      let Some((keep, was_planned)) = state.take_compact(waiting) else {
        return Ok(None);
      };
      let compacts = Compacts {
        keep,
        was_planned,
        forget_what_was_read,
      };
      let begun = self.begin_compacting(state, by, compacts);
      state.has_entered(waiting, begun);
      Ok(Some(begun))
    })?;
    if let Some(begun) = begun {
      let _ = self.shared.saved(begun).await;
    }
    Ok(begun.is_some())
  }

  pub fn drop_compact(&self, waiting: u64) {
    self.shared.change(|state| {
      state.take_compact(waiting);
      state.follow();
    });
  }

  fn begin_compacting(&self, state: &mut State, by: Answerer, compacts: Compacts) -> u64 {
    let (begun, begin) = state.compacts(by, compacts);
    let _ = self.orders.send(Order::Begin(begin.into()));
    begun
  }
}

fn ends_with_summary(look: &Connection, chat: ChatId, by: &Begun) -> rusqlite::Result<bool> {
  let mut find = look.prepare_cached("SELECT entry FROM chat_entries WHERE chat = ? ORDER BY number DESC LIMIT 2")?;
  let last = find.query_map([sql(chat)], |row| {
    Ok(serde_json::from_str::<Entry>(row.get_ref(0)?.as_str()?).ok())
  })?;
  let last: Vec<_> = last.collect::<Result<_, _>>()?;
  let what = |at: usize| last.get(at).and_then(Option::as_ref).map(|entry| &entry.what);
  let is_done = matches!(what(0), Some(What::Compacted(Compacted::Done { .. })));
  let is_its = matches!(what(1), Some(What::Compacts { by: its, .. })
    if (&its.agent, &its.account) == (&by.agent, &by.account));
  Ok(is_done && is_its)
}

impl Shared {
  /// Together with the entry it is saved that the agent begins anew, so that a crash leaves both or neither.
  pub fn end_compacting(&self, compacted: Compacted, session: Session) {
    self.change(|state| {
      let is_done = matches!(compacted, Compacted::Done { .. });
      let turn = state.end_compacting(compacted);
      if is_done {
        state.remember(Session { turn, ..session });
      }
    });
  }
}
