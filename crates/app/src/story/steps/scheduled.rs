use std::sync::Arc;

use simpleharness_link::later::{Every, Times};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::words::ByClock;

use crate::story::Goes;

const DAY: &str = "%A, %d %B %Y, %H:%M";

impl Goes {
  /// By the sentence with which `schedule` answers: `09:00` in the call says neither on which day nor in which zone.
  pub fn read(answer: &str, planned_at: u64) -> Option<Self> {
    let (_, goes) = answer
      .strip_prefix("Planned with the number ")?
      .split_once(": it goes ")?;
    let (every, clock) = match goes.strip_prefix("every ") {
      Some(often) => {
        let (every, clock) = every(often.split_once(',')?.0)?;
        (Some(every), clock)
      }
      None => (None, ""),
    };
    let (_, first) = goes.split_once("on ")?;
    let (first, rest) = ByClock::read(DAY, first)?;
    // If the answer was cut, "18:3" can have been 18:30.
    if !rest.starts_with(['.', ',']) {
      return None;
    }
    Some(Self {
      planned_at,
      first,
      every,
      clock: clock.to_owned(),
    })
  }

  /// Whoever draws it renders with each minute, because "tomorrow" is "today" at midnight.
  pub fn says(&self, words: &Words, clock: &Clock) -> Arc<str> {
    let (now, zone) = (clock.by_the_minute(), clock.zone());
    let times = Times {
      next: self.first.millis(&zone),
      every: self.every,
      clock: self.clock.clone(),
      end: None,
    };
    words.planned_with_the_first(&times, self.planned_at, now, &zone)
  }
}

fn every(often: &str) -> Option<(Every, &str)> {
  if let Some(clock) = often.strip_prefix("day at ") {
    return Some((Every::Day, clock));
  }
  if let Some(clock) = often.strip_prefix("weekday at ") {
    return Some((Every::Weekday, clock));
  }
  let minutes = often.strip_suffix(" minutes")?.parse().ok()?;
  Some((Every::Minutes(minutes), ""))
}
