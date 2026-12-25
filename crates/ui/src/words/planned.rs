use std::sync::Arc;

use jiff::tz::TimeZone;
use simpleharness_link::later::{Every, Times};

use super::{Until, whole};
use crate::i18n::Words;

const AT: Until = Until {
  today: "words.at.today",
  tomorrow: "words.at.tomorrow",
  from_monday: [
    "words.at.monday",
    "words.at.tuesday",
    "words.at.wednesday",
    "words.at.thursday",
    "words.at.friday",
    "words.at.saturday",
    "words.at.sunday",
  ],
  later: "words.at.later",
};

impl Words {
  pub fn planned(&self, times: &Times, now: u64, zone: &TimeZone) -> Arc<str> {
    match times.every {
      None => self.over(&AT, times.next, now, zone),
      Some(Every::Day) => self.t_args("words.every.day", [("time", &times.clock)]),
      Some(Every::Weekday) => self.t_args("words.every.weekday", [("time", &times.clock)]),
      Some(Every::Minutes(minutes)) => self.t_count("words.every.minutes", whole(minutes.into())),
    }
  }

  /// `None` for what has no end, or goes only once.
  pub fn planned_end(&self, times: &Times, now: u64, zone: &TimeZone) -> Option<Arc<str>> {
    let end = times.end.as_ref()?;
    let last = self.over(&AT, end.last, now, zone);
    Some(self.t_count_args("words.every.end", whole(end.times.into()), [("last", last)]))
  }
}
