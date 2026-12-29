use std::sync::Arc;

use simpleharness_ui::step::State;

use crate::story::{AtWork, Does, Line, Says};

/// What is over before is not told of, and what is told of stands at least as long.
const MOMENT: u64 = 500;
const LONGEST: u64 = 2 * MOMENT;
const COUNTS_AFTER: u64 = 3000;

#[derive(Clone, Debug, PartialEq)]
pub enum Now {
  Thinks,
  Writes,
  Waits,
  /// The one that runs longest comes first.
  Runs(Arc<[Arc<Line>]>),
}

impl Now {
  fn is_a_step(&self) -> bool {
    matches!(self, Self::Waits | Self::Runs(_))
  }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Told {
  pub now: Now,
  pub since: u64,
  pub counts: bool,
}

/// All times are in milliseconds since 1970.
#[derive(Default)]
pub struct Pace {
  turn: u64,
  told: Option<(Now, u64)>,
  thinks_since: Option<u64>,
  /// When it began to think after a step that was told of.
  after_a_step: Option<u64>,
  step_was_over: Option<u64>,
}

impl Pace {
  /// With when it is to be asked again, if nothing happens before.
  pub fn at(&mut self, now: u64, work: &AtWork) -> (Told, Option<u64>) {
    if self.turn != work.turn && self.turn != 0 {
      *self = Self::default();
    }
    self.turn = work.turn;
    let (is, next) = self.is_at(now, work);
    let (is, until) = self.stays(now, is, next);
    let (says, since) = self.told.insert(is).clone();
    let counts_at = since + COUNTS_AFTER;
    let counts = now >= counts_at;
    let next = [next, until, (!counts).then_some(counts_at)]
      .into_iter()
      .flatten()
      .min();
    let told = Told {
      now: says,
      since,
      counts,
    };
    (told, next)
  }

  /// With when a step that has begun is to be told of.
  fn is_at(&mut self, now: u64, work: &AtWork) -> ((Now, u64), Option<u64>) {
    let steps = || work.running.iter().filter_map(|line| Some((since(line)?, line)));
    let is_long = |since: u64| since + MOMENT <= now;
    let long: Arc<[_]> = steps()
      .filter(|(since, _)| is_long(*since))
      .map(|(_, line)| line.clone())
      .collect();
    let waits = work.running.is_empty() && work.does == Does::Waits;
    let next = steps().map(|(since, _)| since).chain(waits.then_some(work.since));
    let next = next.filter(|since| !is_long(*since)).min().map(|since| since + MOMENT);
    let first = long.first().and_then(|line| since(line));
    let is = if let Some(since) = first {
      (Now::Runs(long), since)
    } else if work.running.is_empty() && work.does == Does::Writes {
      (Now::Writes, work.since)
    } else if waits && is_long(work.since) {
      (Now::Waits, work.since)
    } else {
      let began = steps().next().map_or(work.since, |(since, _)| since);
      (Now::Thinks, *self.thinks_since.get_or_insert(began))
    };
    if is.0 != Now::Thinks {
      self.thinks_since = None;
    }
    (is, next)
  }

  /// With until when something else is told than what is.
  fn stays(&mut self, now: u64, is: (Now, u64), next: Option<u64>) -> ((Now, u64), Option<u64>) {
    let Some(told) = self.told.clone() else {
      return (is, None);
    };
    if told.0.is_a_step() && is.0 == Now::Thinks {
      let over = *self.step_was_over.get_or_insert(now);
      let until = next.filter(|next| *next <= over + LONGEST).max(Some(over + MOMENT));
      if until > Some(now) {
        return (told, until);
      }
      self.after_a_step = Some(now);
    } else if told.0 == Now::Thinks && is.0.is_a_step() {
      let until = self.after_a_step.map(|since| since + MOMENT);
      if until > Some(now) {
        return (told, until);
      }
    }
    if is.0 != Now::Thinks {
      self.after_a_step = None;
    }
    self.step_was_over = None;
    (is, None)
  }
}

pub fn since(line: &Line) -> Option<u64> {
  match &line.says {
    Says::Step(step) => match step.state {
      State::Running { since } => Some(since),
      _ => None,
    },
    _ => None,
  }
}
