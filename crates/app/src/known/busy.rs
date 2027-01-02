use std::sync::Arc;

use simpleharness_link::chat::{Now, Outcome};
use simpleharness_link::messages::Shown;
use simpleharness_link::worktree::Stage;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::rows::Mark;

use crate::known::{Connection, Known};

impl Known {
  pub fn is_away(&self) -> bool {
    let is_away = |connection: &Connection| matches!(connection, Connection::Again | Connection::Gone { .. });
    self.0.connection.with(is_away)
  }

  /// The runner does not count among the commands what runs in the terminal of the chat, and it would end as well.
  pub fn with_its_terminal(&self, shown: &Arc<Shown>) -> Arc<Shown> {
    match self.terminals().running(shown.chat.id) {
      0 => shown.clone(),
      running => Arc::new(Shown {
        commands: shown.commands.saturating_add(running),
        ..Shown::clone(shown)
      }),
    }
  }

  pub fn mark(&self, shown: &Shown) -> Option<Mark> {
    let chat = &shown.chat;
    // Both are read even where one of them decides nothing: a memo follows only what its first run has read.
    let is_away = self.is_away();
    let seen = &self.0.remembered.seen;
    let (is_seen, is_missed) = seen.with(|seen| (seen.knows(chat), !seen.knows_what_was_missed(chat)));
    let is_wanted = chat
      .worktree
      .as_ref()
      .is_some_and(|worktree| worktree.stage == Stage::Wanted);
    match (chat.now, chat.ended) {
      // The turn went with the runner, and `ended` is still about the one before it.
      (Now::Waiting | Now::Working, _) if is_away => None,
      (Now::Waiting, _) => Some(Mark::Needs),
      (Now::Working, _) => Some(Mark::Works),
      (Now::Idle, _) if is_missed => Some(Mark::Needs),
      (Now::Idle, _) if is_seen => None,
      (Now::Idle, Some(Outcome::Failed | Outcome::Interrupted)) => Some(Mark::Needs),
      (Now::Idle, Some(Outcome::Done)) => Some(Mark::New),
      // Its first message has not gone, for its worktree could not be made.
      (Now::Idle, None) if is_wanted => Some(Mark::Needs),
      (Now::Idle, Some(Outcome::Stopped) | None) => None,
    }
  }
}

/// The order counts: lists are sorted by it, the more urgent first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Busy {
  Waits,
  Works,
  Runs(u32),
}

impl Busy {
  pub fn of(shown: &Shown) -> Option<Self> {
    match shown.chat.now {
      Now::Waiting => Some(Self::Waits),
      Now::Working => Some(Self::Works),
      Now::Idle => (shown.commands > 0).then_some(Self::Runs(shown.commands)),
    }
  }

  pub fn says(self, words: &Words) -> Arc<str> {
    match self {
      Self::Waits => words.t("busy.waits"),
      Self::Works => words.t("busy.works"),
      Self::Runs(commands) => {
        let commands = usize::try_from(commands).unwrap_or(usize::MAX);
        words.t_count("busy.runs", commands)
      }
    }
  }
}
