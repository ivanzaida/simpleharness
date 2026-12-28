use rusqlite::{Connection, OptionalExtension, Transaction, params};
use simpleharness_link::chat::{Begun, ChatId, Compacted, Entry, What};
use simpleharness_link::turn::{Step, SumsUp};

use super::database::{raw, sql};
use super::kind::Kind;
use super::memory;

pub(crate) const TABLES: &str = "
  -- How much a model holds, as its agent has said it. Claude Code says so only at the end of a turn.
  CREATE TABLE context_windows (
    agent TEXT NOT NULL,
    account TEXT NOT NULL,
    -- Empty for the one that an agent takes by itself.
    model TEXT NOT NULL,
    tokens INTEGER NOT NULL,
    PRIMARY KEY (agent, account, model)
  ) STRICT, WITHOUT ROWID;
";

/// How full the context of one agent is, in tokens.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Fill {
  window: Option<u64>,
  /// What it held when it began from the memory, or at the last attempt that has come to nothing. `None` until it has said
  /// something since.
  began_with: Option<u64>,
  holds: Option<u64>,
  /// It has shortened its own conversation before the app did.
  was_quicker: bool,
}

impl Fill {
  pub fn look_up(look: &Connection, chat: ChatId, by: &Begun) -> rusqlite::Result<Self> {
    let memory = memory::last(look, chat)?;
    let mut fill = Self {
      window: window(look, by)?,
      began_with: (memory == 0).then_some(0),
      ..Self::default()
    };
    let is_it = |other: &Begun| (&other.agent, &other.account) == (&by.agent, &by.account);
    let (mut works, mut sums_up) = (false, false);
    raw(look, chat, memory, |_, entry| {
      let is_wanted = matches!(Kind::of(entry), Kind::Begun | Kind::Compacts | Kind::Compacted)
        || works && entry.contains(r#""what":{"step":{"context":"#);
      if !is_wanted {
        return true;
      }
      match serde_json::from_str::<Entry>(entry).map(|entry| entry.what) {
        Ok(What::Begun(by)) => works = is_it(&by),
        Ok(What::Compacts { by, .. }) => sums_up = is_it(&by),
        Ok(What::Compacted(compacted)) if sums_up => match compacted {
          Compacted::Failed(_) | Compacted::Stopped => fill.came_to_nothing(),
          // In a chat of an older version it has begun anew with it.
          Compacted::Done { .. } => (fill.began_with, fill.holds) = (None, None),
          Compacted::Memory(_) | Compacted::Interrupted => {}
        },
        Ok(What::Step(step)) => fill.hear(&step),
        _ => {}
      }
      true
    })?;
    Ok(fill)
  }

  pub fn hear(&mut self, step: &Step) {
    match step {
      Step::Context(tokens) => {
        self.began_with.get_or_insert(*tokens);
        self.holds = Some(*tokens);
      }
      // One that is too small for what it was told shortens that for itself, and nobody else has anything of it.
      Step::SumsUp(SumsUp::Done) => self.was_quicker |= self.holds.is_some_and(|holds| self.is_enough_new(holds)),
      _ => {}
    }
  }

  /// `true` if it was not known before.
  pub fn hears_of_window(&mut self, tokens: u64) -> bool {
    self.window.replace(tokens) != Some(tokens)
  }

  pub fn came_to_nothing(&mut self) {
    self.began_with = self.holds.or(self.began_with);
    self.was_quicker = false;
  }

  /// `holds` is what the agent counts itself, with what its tools have answered since.
  pub fn is_full(&self, holds: Option<u64>) -> bool {
    let (Some(window), Some(holds)) = (self.window, self.holds.max(holds)) else {
      return false;
    };
    let is_full = u128::from(holds) * 10 >= u128::from(window) * 9;
    is_full && self.is_new_in(window, holds)
  }

  /// After a turn.
  pub fn wants_memory(&self) -> bool {
    self.was_quicker || self.is_full(None)
  }

  fn is_enough_new(&self, holds: u64) -> bool {
    match self.window {
      Some(window) => self.is_new_in(window, holds),
      None => self.began_with.is_some(),
    }
  }

  fn is_new_in(&self, window: u64, holds: u64) -> bool {
    let new = self.began_with.map_or(0, |began_with| holds.saturating_sub(began_with));
    window > 0 && u128::from(new) * 10 >= u128::from(window)
  }
}

fn window(look: &Connection, by: &Begun) -> rusqlite::Result<Option<u64>> {
  let find = "SELECT tokens FROM context_windows WHERE agent = ? AND account = ? AND model = ?";
  let model = by.model.as_deref().unwrap_or_default();
  let found = look.query_row(find, params![by.agent, by.account, model], |row| {
    row.get(0).map(i64::unsigned_abs)
  });
  found.optional()
}

pub(super) fn keep_window(change: &Transaction, by: &Begun, tokens: u64) -> rusqlite::Result<()> {
  let keep = "INSERT OR REPLACE INTO context_windows VALUES (?, ?, ?, ?)";
  let model = by.model.as_deref().unwrap_or_default();
  change
    .execute(keep, params![by.agent, by.account, model, sql(tokens)])
    .map(drop)
}

#[cfg(test)]
mod tests {
  use super::*;

  fn fill(window: u64, contexts: &[u64]) -> Fill {
    let mut fill = Fill {
      window: Some(window),
      began_with: Some(0),
      ..Fill::default()
    };
    contexts.iter().for_each(|tokens| fill.hear(&Step::Context(*tokens)));
    fill
  }

  #[test]
  fn memory_is_due_at_ninety_percent() {
    assert!(!fill(1_000, &[899]).wants_memory());
    assert!(fill(1_000, &[899, 900]).wants_memory());
    let mut unknown = Fill {
      window: None,
      ..fill(1, &[950])
    };
    assert!(!unknown.wants_memory());
    assert!(unknown.hears_of_window(1_000) && !unknown.hears_of_window(1_000));
    assert!(unknown.wants_memory());
    // With what its tools have answered since.
    assert!(fill(1_000, &[700]).is_full(Some(900)));
    assert!(!fill(0, &[0]).wants_memory());
  }

  #[test]
  fn memory_is_not_made_again_before_a_tenth_is_new() {
    let mut full = fill(1_000, &[900]);
    full.came_to_nothing();
    for (tokens, wants) in [(900, false), (999, false), (1_000, true)] {
      full.hear(&Step::Context(tokens));
      assert_eq!(full.wants_memory(), wants, "{tokens}");
    }
    // What it was told is so long that it is nearly full with that alone.
    let mut from_memory = Fill {
      window: Some(1_000),
      ..Fill::default()
    };
    assert!(!from_memory.is_full(Some(950)));
    for (tokens, wants) in [(850, false), (949, false), (950, true)] {
      from_memory.hear(&Step::Context(tokens));
      assert_eq!(from_memory.wants_memory(), wants, "{tokens}");
    }
  }

  #[test]
  fn memory_is_made_after_an_agent_was_quicker_but_not_for_one_that_is_too_small() {
    let done = Step::SumsUp(SumsUp::Done);
    let mut quicker = fill(1_000, &[700]);
    quicker.hear(&done);
    quicker.hear(&Step::Context(200));
    assert!(quicker.wants_memory());

    let mut too_small = fill(1_000, &[]);
    too_small.hear(&done);
    too_small.hear(&Step::Context(700));
    assert!(!too_small.wants_memory());
    let mut from_memory = Fill::default();
    for step in [Step::Context(700), done] {
      from_memory.hear(&step);
    }
    assert!(from_memory.wants_memory());
  }
}
