use std::path::Path;
use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use simpleharness_link::chat::{Begun, ChatId, Entry, What};
use simpleharness_link::goal::{By, Check, Checked, Goal, OfGoal, Run, State as GoalState, Why};
use simpleharness_link::turn::{Ended, Failure, FailureKind, Helped, HelperNews, Step};

use super::alone::Reason;
use super::database::{self, json, sql};
use super::memory::Cover;
use super::shared::{State, since_1970};
use super::{Answerer, Chat, ChatError};
use crate::clock::Clock;
use crate::times::millis;
use crate::tools::path::seen_from;

mod same;
pub(super) mod transcript;
pub(super) mod words;

use transcript::Transcript;

pub(crate) const TABLES: &str = "
  CREATE TABLE chat_goals (
    chat INTEGER PRIMARY KEY REFERENCES chats ON DELETE CASCADE,
    -- JSON: what is to hold, how that is checked, how it stands, and the message that it began with.
    goal TEXT NOT NULL
  ) STRICT;
";

const MOST_WITHOUT_PROGRESS: u32 = 3;
const LONGEST_SHOWN: usize = 4 * 1024;
const MOST_OFFERED: usize = 8;
const LONGEST_OFFERED: usize = 200;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Kept {
  goal: Goal,
  begun: u64,
  #[serde(default)]
  by: Option<Begun>,
}

#[derive(Clone)]
pub(super) struct ToSave {
  version: u64,
  kept: Option<Kept>,
}

#[derive(Default)]
pub(super) struct Own {
  kept: Option<Kept>,
  times_changed: u64,
  is_checked: bool,
  without_progress: u32,
  said_last: Option<String>,
  others_work: bool,
  version: u64,
  saved: u64,
  /// `None` once the chat is gone.
  clock: Option<Arc<dyn Clock>>,
}

#[derive(Clone, Debug)]
pub struct Due {
  times_changed: u64,
  pub condition: String,
  pub check: Check,
  pub is_checked: bool,
  pub by: Begun,
  pub said_last: Option<String>,
}

impl Own {
  pub fn new(kept: Option<Kept>, clock: Arc<dyn Clock>) -> Self {
    Self {
      kept,
      clock: Some(clock),
      ..Self::default()
    }
  }

  pub fn clear(&mut self) {
    *self = Self::default();
  }

  pub fn version(&self) -> u64 {
    self.version
  }

  pub fn is_saved(&self) -> bool {
    self.saved >= self.version
  }

  pub fn to_save(&self) -> Option<ToSave> {
    (!self.is_saved()).then(|| ToSave {
      version: self.version,
      kept: self.kept.clone(),
    })
  }

  pub fn was_saved(&mut self, saved: &ToSave) {
    self.saved = saved.version;
  }

  pub fn shown(&self) -> Option<&Goal> {
    self.kept.as_ref().map(|kept| &kept.goal)
  }

  pub fn is_at_work(&self) -> bool {
    self.shown().is_some_and(|goal| goal.state.is_at_work())
  }

  pub fn is_being_checked(&self) -> bool {
    self.shown().is_some_and(|goal| goal.state == GoalState::Checking)
  }

  fn now(&self) -> u64 {
    self
      .clock
      .as_ref()
      .map_or_else(since_1970, |clock| millis(clock.now().timestamp()))
  }

  fn is(&mut self, state: GoalState) {
    let now = self.now();
    let Some(Kept { goal, .. }) = &mut self.kept else {
      return;
    };
    if goal.state == state {
      return;
    }
    match (goal.since, state.is_at_work()) {
      (Some(since), false) => {
        goal.worked += now.saturating_sub(since);
        goal.since = None;
      }
      (None, true) => goal.since = Some(now),
      _ => {}
    }
    goal.state = state;
    self.version += 1;
  }

  fn begins_anew(&mut self) {
    self.times_changed += 1;
    (self.is_checked, self.without_progress, self.said_last) = (false, 0, None);
  }

  fn begins(&mut self, condition: String, begun: u64) {
    let before = self.kept.take().filter(|kept| kept.goal.state != GoalState::Reached);
    let check = before.map(|kept| kept.goal.check).unwrap_or_default();
    self.begins_anew();
    self.version += 1;
    self.kept = Some(Kept {
      goal: Goal {
        condition,
        check,
        state: GoalState::AtWork,
        worked: 0,
        since: Some(self.now()),
        last: None,
      },
      begun,
      by: None,
    });
  }
}

impl State {
  pub fn goal_begins(&mut self, condition: String, number: u64) {
    self.goal.begins(condition, number);
  }

  fn goal_is(&mut self, state: GoalState) {
    self.goal.is(state);
    if !self.goal.is_saved() {
      self.save_queue();
    }
  }

  /// Has to be asked before every look at whether something follows.
  pub fn goal_goes_on(&mut self) -> bool {
    if !self.goal.is_at_work() {
      return false;
    }
    let waits = self.goal.others_work || self.has_helpers();
    match self.goal.shown().map(|goal| &goal.state) {
      Some(GoalState::WaitsForOthers) if !waits => self.goal_is(GoalState::AtWork),
      Some(GoalState::AtWork | GoalState::Checking) if waits => self.goal_is(GoalState::WaitsForOthers),
      _ => {}
    }
    !waits
  }

  pub fn goal_hears_of_turn(&mut self, reason: Reason) {
    let stands_still = matches!(self.goal.shown(), Some(goal) if matches!(goal.state, GoalState::StandsStill(_)));
    if stands_still && matches!(reason, Reason::Person | Reason::TryAgain) {
      self.goal.begins_anew();
      self.goal_is(GoalState::AtWork);
    }
    if self.goal.is_at_work() {
      self.goal_is(GoalState::AtWork);
    }
  }

  pub fn goal_hears_of_end(&mut self, by: Option<&Begun>, ended: &Ended) {
    let Some(kept) = &mut self.goal.kept else { return };
    if let Some(by) = by {
      kept.by = Some(by.clone());
      self.goal.version += 1;
    }
    (self.goal.is_checked, self.goal.times_changed) = (false, self.goal.times_changed + 1);
    if !self.goal.is_at_work() {
      return;
    }
    match ended {
      Ended::Done => {}
      Ended::Stopped => self.goal_is_paused(),
      Ended::Interrupted => self.goal_is(GoalState::StandsStill(Why::Interrupted)),
      Ended::Failed(why) => {
        let account = by.map(|by| by.account.as_str()).unwrap_or_default();
        self.goal_is(GoalState::StandsStill(why_of(account, why)));
      }
    }
  }

  pub fn goal_is_paused(&mut self) {
    if self.goal.is_at_work() {
      self.goal.times_changed += 1;
      self.goal_is(GoalState::Paused);
    }
  }

  /// The agent then has no word any more of what the last check said.
  pub fn goal_is_summed_up(&mut self) {
    (self.goal.is_checked, self.goal.said_last) = (false, None);
  }

  pub fn is_enough_by_itself(&self) -> bool {
    self.alone.is_enough() && !self.goal.is_at_work()
  }

  /// One that was reached behind there need not hold any more.
  pub fn goal_goes_back(&mut self, before: u64) {
    let Some(kept) = &mut self.goal.kept else { return };
    if kept.begun >= before {
      self.goal.kept = None;
    } else {
      kept.goal.last = None;
      self.goal.is(GoalState::Paused);
    }
    self.goal.begins_anew();
    self.goal.version += 1;
    self.save_queue();
  }

  fn due_goal(&self) -> Option<Due> {
    let is_free = self.follows && self.turn.is_none() && !self.goes_back && !self.gone;
    if !is_free || !self.goal.is_at_work() || self.queue.next().is_some() || self.wakes_next() {
      return None;
    }
    let Kept { goal, by, .. } = self.goal.kept.as_ref()?;
    Some(Due {
      times_changed: self.goal.times_changed,
      condition: goal.condition.clone(),
      check: goal.check.clone(),
      is_checked: self.goal.is_checked,
      by: by.clone()?,
      said_last: goal
        .last
        .as_ref()
        .filter(|last| matches!(last.by, By::Model { .. }))
        .map(|last| last.said.clone()),
    })
  }

  fn is_due(&self, due: &Due) -> bool {
    self
      .due_goal()
      .is_some_and(|now| now.times_changed == due.times_changed)
  }

  fn goal_was_checked(&mut self, mut checked: Checked, files_changed: bool) {
    checked.said = self.masks.text(checked.said);
    let said = match &checked.by {
      By::Command { .. } => same::without_times(&checked.said),
      By::Model { .. } => checked.said.trim().to_lowercase(),
    };
    let is_same = !files_changed && self.goal.said_last.as_ref() == Some(&said);
    self.goal.without_progress = if is_same { self.goal.without_progress + 1 } else { 0 };
    self.goal.said_last = Some(said);
    self.goal.is_checked = true;
    let state = match checked.holds {
      true => GoalState::Reached,
      false if self.goal.without_progress >= MOST_WITHOUT_PROGRESS => GoalState::StandsStill(Why::NoProgress),
      false => GoalState::AtWork,
    };
    self.append(What::Checked(checked.clone()).into());
    if let Some(kept) = &mut self.goal.kept {
      let from = checked.said.len().saturating_sub(LONGEST_SHOWN);
      let said = checked.said[checked.said.ceil_char_boundary(from)..].to_owned();
      kept.goal.last = Some(Checked { said, ..checked });
      self.goal.version += 1;
    }
    self.goal_is(state);
    self.follow();
  }
}

pub fn why_of(account: &str, why: &Failure) -> Why {
  match why.kind {
    FailureKind::AtLimit { until } => Why::AtLimit {
      account: account.into(),
      until,
    },
    _ => Why::Failed(why.told.clone()),
  }
}

impl Chat {
  pub fn goal(&self) -> Option<Goal> {
    self.shared.state().goal.shown().cloned()
  }

  /// `None` as long as something else goes first.
  pub fn goal_is_due(&self) -> Option<Due> {
    self.shared.state().due_goal()
  }

  pub async fn goal_is_no_longer_due(&self, due: &Due) {
    self
      .shared
      .until(|state| (state.gone || !state.is_due(due)).then_some(()))
      .await;
  }

  pub fn goal_is_being_checked(&self, due: &Due) {
    self.if_due(due, |state| state.goal_is(GoalState::Checking));
  }

  pub fn goal_was_not_checked(&self) {
    self.shared.change(|state| {
      if state.goal.is_being_checked() {
        state.goal_is(GoalState::AtWork);
      }
      state.follow();
    });
  }

  pub fn goal_was_checked(&self, due: &Due, checked: Checked, files_changed: bool) {
    self.if_due(due, |state| state.goal_was_checked(checked, files_changed));
  }

  pub fn goal_stands_still(&self, due: &Due, why: Why) {
    self.if_due(due, |state| {
      state.goal_is(GoalState::StandsStill(why));
      state.follow();
    });
  }

  fn if_due(&self, due: &Due, change: impl FnOnce(&mut State)) {
    self.shared.change(|state| {
      if state.is_due(due) {
        change(state);
      }
    });
  }

  /// `false` if something else has come first.
  pub async fn goes_on_for_goal(&self, due: &Due, by: Answerer) -> Result<bool, ChatError> {
    let is_due = |state: &mut State| state.is_due(due);
    match self.begin_by_itself(Reason::Goal, by, is_due).await {
      Err(ChatError::Working) => Ok(false),
      begun => begun,
    }
  }

  pub fn others_work(&self, work: bool) {
    let is_news = self.shared.state().goal.others_work != work;
    if is_news {
      self.shared.change(|state| {
        state.goal.others_work = work;
        state.follow();
      });
    }
  }

  pub async fn change_goal(&self, does: OfGoal, by: Option<Begun>) -> Result<(), ChatError> {
    self.shared.change(|state| {
      state.can_be_saved()?;
      if state.goes_back {
        return Err(ChatError::Working);
      }
      let Some(kept) = &mut state.goal.kept else {
        return Err(ChatError::NoGoal);
      };
      match does {
        OfGoal::Pause => state.goal_is_paused(),
        OfGoal::GoOn(_) => {
          kept.by = by.or(kept.by.take());
          if kept.goal.state != GoalState::Reached && !kept.goal.state.is_at_work() {
            state.goal.begins_anew();
            state.goal_is(GoalState::AtWork);
            state.hears_the_person();
          }
        }
        OfGoal::End => {
          state.goal.kept = None;
          state.goal.begins_anew();
        }
        OfGoal::CheckWith(check) => {
          (kept.goal.check, kept.goal.last) = (check, None);
          state.goal.begins_anew();
          if state.goal.is_being_checked() {
            state.goal_is(GoalState::AtWork);
          }
        }
      }
      state.goal.version += 1;
      state.save_queue();
      state.follow();
      Ok(())
    })?;
    let kept = |state: &mut State| (state.gone || state.goal.is_saved() || state.trouble.is_some()).then_some(());
    self.shared.until(kept).await;
    Ok(())
  }

  pub fn goal_is_broken_off(&self) {
    self.shared.change(|state| {
      if state.goal.is_at_work() {
        state.goal_is(GoalState::StandsStill(Why::Interrupted));
      }
    });
  }

  pub async fn told_to_a_judge(&self, cover: Cover) -> Result<String, ChatError> {
    self.shared.all_saved().await;
    let begun = self.shared.state().goal.kept.as_ref().map_or(0, |kept| kept.begun);
    let chat = self.id();
    let told = self.shared.store.read(move |look| {
      let mut transcript = Transcript::for_a_judge(cover);
      database::between(look, chat, begun.saturating_sub(1), u64::MAX, |entry| {
        transcript.add(entry)
      })?;
      Ok(transcript.told())
    });
    Ok(told.await?)
  }

  pub async fn commands_that_ran(&self, folder_of_chat: &Path) -> Result<Vec<Run>, ChatError> {
    self.shared.all_saved().await;
    let (chat, folder) = (self.id(), folder_of_chat.to_owned());
    let ran = self.shared.store.read(move |look| what_ran(look, chat, &folder));
    Ok(ran.await?)
  }
}

fn what_ran(look: &Connection, chat: ChatId, folder: &Path) -> rusqlite::Result<Vec<Run>> {
  let mut backwards = look.prepare_cached(
    "SELECT entry FROM chat_entries WHERE chat = ? AND instr(entry, '\"tool\":\"run_command\"') ORDER BY number DESC",
  )?;
  let mut rows = backwards.query([sql(chat)])?;
  let mut ran: Vec<Run> = Vec::new();
  while let Some(row) = rows.next()?
    && ran.len() < MOST_OFFERED
  {
    let entry = serde_json::from_str::<Entry>(row.get_ref(0)?.as_str()?);
    let Ok(
      What::Step(Step::ToolCall(call))
      | What::Helped(Helped {
        what: HelperNews::Step(Step::ToolCall(call)),
        ..
      }),
    ) = entry.map(|entry| entry.what)
    else {
      continue;
    };
    if call.tool != "run_command" || call.arguments["run_in_background"] == true {
      continue;
    }
    let word = |name: &str| {
      let word = call.arguments[name].as_str()?.trim();
      (!word.is_empty()).then(|| word.to_owned())
    };
    let is_short = |command: &String| command.lines().count() == 1 && command.len() <= LONGEST_OFFERED;
    let Some(command) = word("command").filter(is_short) else {
      continue;
    };
    let run = Run {
      command,
      shell: word("shell"),
      folder: word("workdir").and_then(|workdir| seen_from(folder, &workdir)),
    };
    if !ran.iter().any(|known| known.looks_like(&run)) {
      ran.push(run);
    }
  }
  Ok(ran)
}

pub(super) fn save(change: &Transaction, chat: ChatId, new: &ToSave) -> rusqlite::Result<()> {
  match &new.kept {
    Some(kept) => change.execute(
      "INSERT OR REPLACE INTO chat_goals VALUES (?, ?)",
      params![sql(chat), json(kept)?],
    )?,
    None => change.execute("DELETE FROM chat_goals WHERE chat = ?", [sql(chat)])?,
  };
  Ok(())
}

/// One that was at work is held until the person says something, as all that a new runner finds.
pub(super) fn find(look: &Connection, chat: ChatId) -> rusqlite::Result<Option<Kept>> {
  let find = "SELECT goal, (SELECT entry ->> '$.at' FROM chat_entries WHERE chat = ?1 ORDER BY number DESC LIMIT 1)
              FROM chat_goals WHERE chat = ?1";
  let found = look.query_row(find, [sql(chat)], |row| {
    let kept = serde_json::from_str::<Kept>(row.get_ref(0)?.as_str()?);
    Ok((kept, row.get::<_, Option<i64>>(1)?.map(i64::unsigned_abs)))
  });
  let Some((kept, last_heard)) = found.optional()? else {
    return Ok(None);
  };
  let mut kept = match kept {
    Ok(kept) => kept,
    Err(error) => {
      tracing::error!(%error, chat, "the goal of a chat cannot be read");
      return Ok(None);
    }
  };
  let goal = &mut kept.goal;
  if goal.state.is_at_work() {
    let since = goal.since.take();
    let worked = since.zip(last_heard).map(|(since, last)| last.saturating_sub(since));
    goal.worked += worked.unwrap_or_default();
    goal.state = GoalState::StandsStill(Why::Interrupted);
  }
  Ok(Some(kept))
}

#[cfg(test)]
mod tests {
  use std::collections::HashSet;

  use simpleharness_link::approval::Mode;
  use simpleharness_link::chat::Message;
  use simpleharness_link::commands::Command;

  use super::super::Chats;
  use super::super::alone::tests::{by, is_done};
  use super::*;
  use crate::store::Store;

  #[tokio::test]
  async fn goal_is_waited_for_no_more_if_others_are_done_while_the_chat_goes_back_to_before_it_or_later() {
    let folder = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&folder.path().join("a.db")).unwrap());
    let chats = Chats::open(store).await.unwrap();
    for (back_to, state) in [("/goal All tests pass", None), ("Thank you.", Some(GoalState::Paused))] {
      let chat = chats.begin("app", Mode::Read).await.unwrap();
      chat.others_work(true);
      let mut begun = 0;
      for (text, command) in [("/goal All tests pass", Some(Command::Goal)), ("Thank you.", None)] {
        if text == back_to {
          begun = chat.newest() + 1;
        }
        let message = Message {
          text: text.into(),
          images: Vec::new(),
          command,
          device: None,
        };
        chat.say(message, by()).await.unwrap();
        is_done(&chat).await;
      }
      let others_are_done = async {
        chat.shared.until(|state| state.goes_back.then_some(())).await;
        chat.others_work(false);
        assert!(chat.shared.state().goes_back, "the chat still goes back");
      };
      let goes_back = chat.go_back(begun, HashSet::new(), None, |_| ());
      let (went_back, ()) = tokio::join!(goes_back, others_are_done);
      went_back.unwrap();
      assert_eq!(chat.goal().map(|goal| goal.state), state);
      assert!(!chat.shared.state().follows, "nothing goes on in this chat");
    }
  }
}
