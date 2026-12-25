use std::sync::Arc;

use simpleharness_link::later::{Every, Times};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::words::ByClock;

use crate::story::Goes;

const DAY: &str = "%A, %d %B %Y, %H:%M";

impl Goes {
  /// By the sentence with which `schedule` answers: `09:00` in the call says neither on which day nor in which zone.
  pub fn read(answer: &str) -> Option<Self> {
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
    let (_, next) = goes.split_once("on ")?;
    Some(Self {
      next: ByClock::read(DAY, next)?,
      every,
      clock: clock.to_owned(),
    })
  }

  /// Whoever draws it renders with each minute, because "tomorrow" is "today" at midnight.
  pub fn says(&self, words: &Words, clock: &Clock) -> Arc<str> {
    let (now, zone) = (clock.by_the_minute(), clock.zone());
    let times = Times {
      next: self.next.millis(&zone),
      every: self.every,
      clock: self.clock.clone(),
      end: None,
    };
    words.planned(&times, now, &zone)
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
