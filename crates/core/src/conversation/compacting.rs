//! We ask each agent in the same way: Claude Code 2.1.358 has a `/compact` only if it is started with all of its own commands, and
//! Codex 0.180.0 only in its `app-server`, where it takes no words on what to keep.

use std::sync::Arc;

use futures_util::future::BoxFuture;
use rusqlite::Connection;
use simpleharness_link::chat::{ChatId, Compacted, Entry, What};
use simpleharness_link::memory::{Memory, Written};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Failure, FailureKind, Step, Usage, take_back};
use tokio_util::sync::CancellationToken;

use super::database::{Session, sql};
use super::keeper::Order;
use super::memory::{self, Cover, Parts, SpelledOut};
use super::shared::{New, Running, Shared, State};
use super::{Answerer, Chat, ChatError};
use crate::tools::{ToolAnswer, ToolCall, ToolDefinition, Toolbox};

/// Every agent has it in each of its requests from then on.
const LONGEST: usize = 64 * 1024;
/// A model that has been told so often that nothing runs now does not write anything any more.
const MOST_CALLS: u32 = 8;
pub(super) const NOTHING_RUNS: &str =
  "Nothing was done. You are only to write the memory now, and no tool runs for that. Answer with it.";

pub(super) struct Compacts {
  pub begun: u64,
  pub by: Answerer,
  pub keep: String,
  pub alone: bool,
  /// The turn waits for it and has the same `stop`.
  pub in_turn: bool,
  pub stop: CancellationToken,
}

impl Compacts {
  pub fn request(&self) -> String {
    memory::request(&self.keep, !self.alone)
  }

  pub fn session(&self, turn: u64) -> Session {
    Session {
      agent: self.by.name.clone(),
      account: self.by.account.clone(),
      name: None,
      turn,
    }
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
  usage: Option<Usage>,
  /// Not that of the person, who would hold back what waits as well.
  stop: CancellationToken,
}

impl Summary {
  pub fn new(stop: CancellationToken) -> Self {
    Self {
      text: String::new(),
      calls: 0,
      usage: None,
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
      Step::Usage(usage) => self.usage = Some(usage.clone()),
      _ => {}
    }
    if !self.can_become_one() {
      self.stop.cancel();
    }
  }

  fn can_become_one(&self) -> bool {
    self.calls <= MOST_CALLS && self.text.len() <= LONGEST
  }

  pub fn done(self, agent: &str) -> Result<(Written, Option<Usage>), Compacted> {
    match self.text.trim().is_empty() || !self.can_become_one() {
      true => Err(failed(told!("compact.no_summary", agent))),
      false => Ok((memory::read(&self.text), self.usage)),
    }
  }
}

pub(super) fn failed(told: Told) -> Compacted {
  Compacted::Failed(Failure {
    kind: FailureKind::Other,
    told,
  })
}

impl State {
  fn compacts(&mut self, by: Answerer, keep: String, was_planned: bool, alone: bool) -> Compacts {
    self.follows = false;
    match alone {
      true => self.suggestion_stops(),
      false => self.suggestion_goes(),
    }
    let stop = CancellationToken::new();
    let begun = self.append_compacts(&by, keep.clone(), was_planned, alone);
    self.turn = Some(Running::compacting(begun, &by, stop.clone()));
    Compacts {
      begun,
      by,
      keep,
      alone,
      in_turn: false,
      stop,
    }
  }

  fn append_compacts(&mut self, by: &Answerer, keep: String, was_planned: bool, alone: bool) -> u64 {
    let by = by.begun();
    let what = New::from(What::Compacts { by, keep, alone });
    self.append(what.planned_if(was_planned))
  }

  /// `None` if the turn is over by now or is to end.
  pub fn compacts_in_turn(&mut self, turn: u64, by: Answerer) -> Option<Compacts> {
    let running = self.turn.as_ref().filter(|running| running.begun == turn)?;
    let stop = running.stop.clone();
    if stop.is_cancelled() || self.asks_the_person() || self.can_be_saved().is_err() {
      return None;
    }
    Some(Compacts {
      begun: self.append_compacts(&by, String::new(), false, true),
      by,
      keep: String::new(),
      alone: true,
      in_turn: true,
      stop,
    })
  }

  /// Before anything that waits begins, unless that is a `/compact` of the person, which can say what to keep.
  pub fn compacts_after_turn(&mut self, by: Answerer) -> Option<Compacts> {
    let waits = self.queue.next().is_some_and(|next| self.queue.is_compact(next));
    let is_free = self.turn.is_none() && !self.goes_back && !waits && !self.asks_the_person();
    (is_free && self.can_be_saved().is_ok()).then(|| self.compacts(by, String::new(), false, true))
  }
}

impl Chat {
  pub async fn can_compact(&self) -> Result<(), ChatError> {
    self.shared.all_saved().await;
    if self.shared.state().outcome.is_none() {
      return Err(ChatError::NothingToCompact);
    }
    let chat = self.id();
    let by = self.shared.store.read(move |look| ends_with_memory(look, chat));
    match by.await? {
      Some(agent) => Err(ChatError::CompactedAlready(agent)),
      None => Ok(()),
    }
  }

  pub async fn compact(&self, keep: String, by: Answerer) -> Result<(), ChatError> {
    let begun = self.shared.change(|state| {
      state.can_begin()?;
      Ok::<_, ChatError>(self.begin_compacting(state, by, keep, false))
    })?;
    let _ = self.shared.saved(begun).await;
    Ok(())
  }

  /// `false` if it is not the next one any more.
  pub async fn send_compact(&self, waiting: u64, by: Answerer) -> Result<bool, ChatError> {
    let begun = self.shared.change(|state| {
      if state.turn.is_some() || state.goes_back {
        return Err(ChatError::Working);
      }
      state.can_be_saved()?;
      let Some((keep, was_planned)) = state.take_compact(waiting) else {
        return Ok(None);
      };
      let begun = self.begin_compacting(state, by, keep, was_planned);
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

  fn begin_compacting(&self, state: &mut State, by: Answerer, keep: String, was_planned: bool) -> u64 {
    let compacts = state.compacts(by, keep, was_planned, false);
    let begun = compacts.begun;
    let _ = self.orders.send(Order::Compact(compacts.into()));
    begun
  }
}

fn ends_with_memory(look: &Connection, chat: ChatId) -> rusqlite::Result<Option<String>> {
  let mut find = look.prepare_cached("SELECT entry FROM chat_entries WHERE chat = ? ORDER BY number DESC")?;
  let mut backwards = find.query([sql(chat)])?;
  let mut is_memory = false;
  while let Some(row) = backwards.next()? {
    match serde_json::from_str::<Entry>(row.get_ref(0)?.as_str()?).map(|entry| entry.what) {
      Ok(What::Compacted(Compacted::Memory(_))) => is_memory = true,
      Ok(What::Compacts { by, .. }) if is_memory => return Ok(Some(by.agent)),
      // While it was written, a helper can have gone on.
      Ok(What::Helped(_) | What::Changed(_) | What::OfScript { .. }) if is_memory => {}
      _ => return Ok(None),
    }
  }
  Ok(None)
}

impl Shared {
  pub async fn made_memory(
    &self,
    compacts: &Compacts,
    (written, usage): (Written, Option<Usage>),
    cover: Cover,
    spelled_out: Option<SpelledOut>,
  ) -> Result<Memory, ChatError> {
    self.saved(compacts.begun).await?;
    let parts = {
      let state = self.state();
      Parts {
        written,
        goal: state.goal.shown().cloned(),
        files: state.files.clone(),
        tasks: compacts.by.around.tasks(),
        usage,
        commands: compacts.by.commands.clone(),
        spelled_out,
      }
    };
    let chat = self.chat;
    let made = self.store.read(move |look| memory::make(look, chat, parts, &cover));
    Ok(made.await?)
  }

  /// Together with the entry it is saved that the agent begins anew, so that a crash leaves both or neither.
  pub fn end_compacting(&self, compacts: &Compacts, compacted: Compacted) -> u64 {
    self.change(|state| {
      let is_done = matches!(compacted, Compacted::Memory(_));
      let entry = match compacts.in_turn {
        true => {
          if is_done {
            state.goal_is_summed_up();
          }
          state.append(What::Compacted(compacted).into())
        }
        false => state.end_compacting(compacted, compacts.alone),
      };
      if is_done {
        state.remember(compacts.session(entry));
      }
      entry
    })
  }
}
