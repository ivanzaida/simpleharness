use simpleharness_link::chat::{Now, Outcome};
use simpleharness_link::messages::Shown;
use simpleharness_ui::rows::Mark;
use simpleharness_ui::words;

use crate::known::{Connection, Known};

impl Known {
  pub fn is_away(&self) -> bool {
    let is_away = |connection: &Connection| matches!(connection, Connection::Again | Connection::Gone { .. });
    self.0.connection.with(is_away)
  }

  pub fn mark(&self, shown: &Shown) -> Option<Mark> {
    let chat = &shown.chat;
    // Both are read even where one of them decides nothing: a memo follows only what its first run has read.
    let is_away = self.is_away();
    let is_seen = self.0.remembered.seen.with(|seen| seen.knows(chat));
    match (chat.now, chat.ended) {
      // The turn went with the runner, and `ended` is still about the one before it.
      (Now::Waiting | Now::Working, _) if is_away => None,
      (Now::Waiting, _) => Some(Mark::Needs),
      (Now::Working, _) => Some(Mark::Works),
      (Now::Idle, _) if is_seen => None,
      (Now::Idle, Some(Outcome::Failed | Outcome::Interrupted)) => Some(Mark::Needs),
      (Now::Idle, Some(Outcome::Done)) => Some(Mark::New),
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

  pub fn words(self) -> String {
    match self {
      Self::Waits => "waits for you".to_owned(),
      Self::Works => "working".to_owned(),
      Self::Runs(commands) => {
        let commands = usize::try_from(commands).unwrap_or(usize::MAX);
        words::count(commands, "command", "commands")
      }
    }
  }
}
