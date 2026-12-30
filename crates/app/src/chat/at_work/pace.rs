use std::sync::Arc;

use simpleharness_ui::step::State;

use crate::story::{AtWork, Does, Line, Says, Unanswered};

/// What is over before is not told of, and what is told of stands at least as long.
const MOMENT: u64 = 500;
const LONGEST: u64 = 2 * MOMENT;
const COUNTS_AFTER: u64 = 3000;
/// An agent that has written its text can work for a minute on what it calls next, and says nothing of it.
const WRITES_NO_MORE: u64 = 2000;

type Steps = Arc<[Arc<Line>]>;

#[derive(Clone, Debug, PartialEq)]
pub enum Now {
  Thinks,
  Writes,
  Waits,
  Unanswered(Unanswered),
  SumsUp,
  /// The one that runs longest comes first.
  Runs(Steps),
}

impl Now {
  fn is_a_step(&self) -> bool {
    matches!(self, Self::Waits | Self::Runs(_))
  }

  fn is_still(&self, other: &Self) -> bool {
    match (self, other) {
      (Self::Unanswered(_), Self::Unanswered(_)) => true,
      (Self::Runs(one), Self::Runs(two)) => one.first().map(|line| line.key) == two.first().map(|line| line.key),
      _ => self == other,
    }
  }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Told {
  pub now: Now,
  pub since: u64,
  pub counts: bool,
  pub steps: usize,
  /// Those that still run and have for long enough. The one that runs longest comes first.
  pub running: Steps,
}

#[derive(Default)]
pub struct Pace {
  turn: u64,
  told: Option<(Now, u64)>,
  thinks_since: Option<u64>,
  told_since: u64,
  step_was_over: Option<u64>,
}

impl Pace {
  pub fn at(&mut self, now: u64, work: &AtWork) -> (Told, Option<u64>) {
    if self.turn != work.turn && self.turn != 0 {
      *self = Self::default();
    }
    self.turn = work.turn;
    let (is, running, next) = self.is_at(now, work);
    let (is, until) = self.stays(now, is, next);
    let (says, since) = self.told.insert(is).clone();
    let first = running.first().and_then(|line| self::since(line));
    let since = match work.made.steps {
      0 => since,
      _ => first.map_or(work.made.since, |first| first.min(work.made.since)),
    };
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
      steps: work.made.steps + running.len(),
      running,
    };
    (told, next)
  }

  fn is_at(&mut self, now: u64, work: &AtWork) -> ((Now, u64), Steps, Option<u64>) {
    let steps = || work.running.iter().filter_map(|line| Some((since(line)?, line)));
    let is_long = |since: u64| since + MOMENT <= now;
    let long: Arc<[_]> = steps()
      .filter(|(since, _)| is_long(*since))
      .map(|(_, line)| line.clone())
      .collect();
    let waits = work.running.is_empty() && work.does == Does::Waits;
    let writes_until = Some(work.wrote.max(work.since) + WRITES_NO_MORE);
    let writes_until = writes_until.filter(|until| work.does == Does::Writes && now < *until);
    let next = steps().map(|(since, _)| since).chain(waits.then_some(work.since));
    let next = next.filter(|since| !is_long(*since)).map(|since| since + MOMENT);
    let next = next.chain(writes_until).min();
    let first = long.first().and_then(|line| since(line));
    let is = if let Does::Unanswered(unanswered) = work.does {
      (Now::Unanswered(unanswered), work.since)
    } else if work.does == Does::SumsUp {
      (Now::SumsUp, work.since)
    } else if let Some(since) = first {
      (Now::Runs(long.clone()), since)
    } else if writes_until.is_some() {
      (Now::Writes, work.since)
    } else if waits && is_long(work.since) {
      (Now::Waits, work.since)
    } else {
      let began = steps().next().map_or(work.since, |(since, _)| since);
      let began = if work.does == Does::Writes {
        work.wrote.max(began)
      } else {
        began
      };
      (Now::Thinks, *self.thinks_since.get_or_insert(began))
    };
    if is.0 != Now::Thinks {
      self.thinks_since = None;
    }
    (is, long, next)
  }

  fn stays(&mut self, now: u64, is: (Now, u64), next: Option<u64>) -> ((Now, u64), Option<u64>) {
    let Some(told) = self.told.clone() else {
      let could_be_told = if is.0.is_a_step() { is.1 + MOMENT } else { is.1 };
      self.told_since = could_be_told.min(now);
      return (is, None);
    };
    if told.0.is_still(&is.0) {
      self.step_was_over = None;
      return (is, None);
    }
    let mut until = self.told_since + MOMENT;
    if told.0.is_a_step() && is.0 == Now::Thinks {
      let over = *self.step_was_over.get_or_insert(now);
      let soon = next.filter(|next| *next <= over + LONGEST);
      until = until.max(over + MOMENT).max(soon.unwrap_or_default());
    }
    if until > now {
      return (told, Some(until));
    }
    self.step_was_over = None;
    self.told_since = now;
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

#[cfg(test)]
mod tests {
  use super::*;
  use crate::story::{Did, Key, Made, Opens, Step};

  fn step(number: u64, since: u64) -> Arc<Line> {
    let did = Did {
      key: "steps.group.used",
      key_of_helper: "steps.group.used",
      places: Vec::new(),
      has_chat: false,
    };
    Arc::new(Line {
      key: Key::Entry(number),
      says: Says::Step(Step {
        state: State::Running { since },
        did,
        lines: None,
        result: Vec::new(),
        pictures: Arc::default(),
        opens: Opens::Nothing,
        is_joined: false,
      }),
    })
  }

  fn work(does: Does, since: u64, running: &[(u64, u64)]) -> AtWork {
    AtWork {
      turn: 1,
      behind: 1,
      agent: None,
      does,
      since,
      wrote: since,
      made: Made::default(),
      running: running.iter().map(|(number, since)| step(*number, *since)).collect(),
    }
  }

  fn says(pace: &mut Pace, now: u64, work: &AtWork) -> (String, u64) {
    let (told, _) = pace.at(now, work);
    let says = match told.now {
      Now::Runs(steps) => steps
        .iter()
        .map(|line| line.key.to_string())
        .collect::<Vec<_>>()
        .join(" "),
      now => format!("{now:?}"),
    };
    (says, told.since)
  }

  #[test]
  fn at_work_tells_of_no_step_that_is_over_within_half_a_second() {
    let mut pace = Pace::default();
    let thinks = work(Does::Thinks, 0, &[]);
    assert_eq!(says(&mut pace, 1000, &thinks), ("Thinks".into(), 0));
    let runs = work(Does::Waits, 1000, &[(5, 1000)]);
    let (told, next) = pace.at(1499, &runs);
    assert_eq!((told.now, told.since, next), (Now::Thinks, 0, Some(1500)));
    assert_eq!(
      says(&mut pace, 1499, &work(Does::Thinks, 1499, &[])),
      ("Thinks".into(), 0),
      "it has thought all the time"
    );
    assert_eq!(says(&mut pace, 1500, &runs), ("5".into(), 1000));
  }

  #[test]
  fn at_work_thinks_no_less_than_half_a_second_between_two_steps() {
    let mut pace = Pace::default();
    let runs = work(Does::Waits, 0, &[(5, 0)]);
    assert_eq!(says(&mut pace, 900, &runs), ("5".into(), 0));
    let thinks = work(Does::Thinks, 1000, &[]);
    assert_eq!(says(&mut pace, 1000, &thinks), ("5".into(), 0));
    assert_eq!(says(&mut pace, 1499, &thinks), ("5".into(), 0));
    assert_eq!(says(&mut pace, 1500, &thinks), ("Thinks".into(), 1000));
    let next = work(Does::Waits, 1100, &[(6, 1100)]);
    assert_eq!(says(&mut pace, 1600, &next), ("Thinks".into(), 1000));
    assert_eq!(says(&mut pace, 2000, &next), ("6".into(), 1100));

    let gap = work(Does::Thinks, 3000, &[]);
    assert_eq!(says(&mut pace, 3000, &gap).0, "6");
    let soon = work(Does::Waits, 3300, &[(7, 3300)]);
    assert_eq!(says(&mut pace, 3600, &soon).0, "6", "7 is told of in a moment");
    assert_eq!(says(&mut pace, 3800, &soon).0, "7");
  }

  #[test]
  fn at_work_goes_back_to_thinking_while_one_short_step_follows_the_other() {
    let mut pace = Pace::default();
    says(&mut pace, 900, &work(Does::Waits, 0, &[(5, 0)]));
    for now in (1000..=2000).step_by(100) {
      let short = work(Does::Waits, now, &[(now, now)]);
      let told = says(&mut pace, now, &short).0;
      assert_eq!(told, if now < 1600 { "5" } else { "Thinks" }, "at {now}");
    }
  }

  #[test]
  fn at_work_says_at_once_that_it_writes_and_counts_after_three_seconds() {
    let mut pace = Pace::default();
    says(&mut pace, 900, &work(Does::Waits, 0, &[(5, 0)]));
    let writes = work(Does::Writes, 1000, &[]);
    let (told, next) = pace.at(1000, &writes);
    assert_eq!((told.now, told.counts, next), (Now::Writes, false, Some(3000)));
    let writes = AtWork { wrote: 3500, ..writes };
    let (told, next) = pace.at(4000, &writes);
    assert_eq!((told.now, told.counts, next), (Now::Writes, true, Some(5500)));
  }

  #[test]
  fn at_work_thinks_again_two_seconds_after_the_last_of_a_text() {
    let mut pace = Pace::default();
    let writes = AtWork {
      wrote: 1500,
      ..work(Does::Writes, 1000, &[])
    };
    assert_eq!(says(&mut pace, 3499, &writes), ("Writes".into(), 1000));
    assert_eq!(says(&mut pace, 3500, &writes), ("Thinks".into(), 1500));
    assert_eq!(says(&mut pace, 40_000, &writes), ("Thinks".into(), 1500));
    let goes_on = AtWork {
      wrote: 41_000,
      ..writes
    };
    assert_eq!(says(&mut pace, 41_000, &goes_on).0, "Writes");
  }

  #[test]
  fn at_work_says_that_no_answer_has_come_and_keeps_its_steps() {
    let mut pace = Pace::default();
    let runs = AtWork {
      made: made(2, 1000),
      ..work(Does::Waits, 9000, &[(8, 9000)])
    };
    assert_eq!(pace.at(9800, &runs).0.now, Now::Runs(runs.running.clone()));
    let asks = |attempt| Unanswered {
      attempt,
      of: Some(4),
      at: 20_000,
    };
    for attempt in [2, 3] {
      let silent = AtWork {
        does: Does::Unanswered(asks(attempt)),
        ..runs.clone()
      };
      let (told, _) = pace.at(10_500, &silent);
      assert_eq!(told.now, Now::Unanswered(asks(attempt)));
      assert_eq!((told.steps, told.since, told.running.len()), (3, 1000, 1));
    }
  }

  #[test]
  fn at_work_tells_of_everything_for_half_a_second_at_least() {
    let mut pace = Pace::default();
    says(&mut pace, 900, &work(Does::Waits, 0, &[(5, 0)]));
    let thinks = work(Does::Thinks, 1000, &[]);
    assert_eq!(says(&mut pace, 1000, &thinks).0, "5");
    assert_eq!(says(&mut pace, 1500, &thinks).0, "Thinks");
    let writes = work(Does::Writes, 1600, &[]);
    let (told, next) = pace.at(1600, &writes);
    assert_eq!((told.now, next), (Now::Thinks, Some(2000)));
    assert_eq!(says(&mut pace, 1999, &writes).0, "Thinks");
    assert_eq!(says(&mut pace, 2000, &writes), ("Writes".into(), 1600));
    let thinks = work(Does::Thinks, 2100, &[]);
    assert_eq!(says(&mut pace, 2499, &thinks).0, "Writes");
    assert_eq!(says(&mut pace, 2500, &thinks).0, "Thinks");
    let one = work(Does::Waits, 2500, &[(6, 2500), (7, 2600)]);
    assert_eq!(says(&mut pace, 3100, &one).0, "6 7");
    let other = work(Does::Waits, 2500, &[(7, 2600)]);
    assert_eq!(says(&mut pace, 3200, &other).0, "6 7");
    assert_eq!(says(&mut pace, 3600, &other).0, "7");
  }

  #[test]
  fn at_work_names_the_step_that_has_run_longest_and_only_those_that_are_told_of() {
    let mut pace = Pace::default();
    let runs = work(Does::Waits, 0, &[(5, 0), (6, 200), (7, 900)]);
    assert_eq!(says(&mut pace, 1000, &runs), ("5 6".into(), 0));
    assert_eq!(says(&mut pace, 1400, &runs), ("5 6 7".into(), 0));
    let fewer = work(Does::Waits, 0, &[(7, 900)]);
    assert_eq!(says(&mut pace, 1500, &fewer), ("7".into(), 900));
  }

  fn made(steps: usize, since: u64) -> Made {
    Made {
      steps,
      since,
      lines: (1..=steps).map(|number| step(number as u64, since)).collect(),
    }
  }

  #[test]
  fn at_work_counts_each_step_since_the_last_text_and_its_time_from_the_first() {
    let mut pace = Pace::default();
    let runs = AtWork {
      made: made(3, 1000),
      ..work(Does::Waits, 9000, &[(8, 9000), (9, 9300)])
    };
    let (told, next) = pace.at(9200, &runs);
    assert_eq!((told.steps, told.since, told.counts), (3, 1000, true));
    assert_eq!(next, Some(9500), "a step that has only begun does not count yet");
    assert_eq!(pace.at(9500, &runs).0.steps, 4);
    assert_eq!(pace.at(9800, &runs).0.steps, 5);
    let thinks = AtWork {
      made: made(5, 1000),
      ..work(Does::Thinks, 9900, &[])
    };
    let (told, _) = pace.at(9900, &thinks);
    assert_eq!(
      (told.steps, told.since),
      (5, 1000),
      "over, and still named for a moment"
    );
    assert!(told.running.is_empty());
  }

  #[test]
  fn at_work_begins_its_time_anew_after_a_text() {
    let mut pace = Pace::default();
    let before = AtWork {
      made: made(5, 1000),
      ..work(Does::Thinks, 9000, &[])
    };
    assert!(pace.at(9900, &before).0.counts);
    let (told, _) = pace.at(10_500, &work(Does::Writes, 10_400, &[]));
    assert_eq!((told.steps, told.since, told.counts), (0, 10_400, false));
  }
}
