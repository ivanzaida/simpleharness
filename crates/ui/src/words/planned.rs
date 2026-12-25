use std::sync::Arc;

use jiff::civil::Weekday;
use jiff::tz::TimeZone;
use simpleharness_link::later::{Every, Times};

use super::{Until, local, whole};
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
      None => self.at(times.next, now, zone),
      Some(Every::Day) => self.t_args("words.every.day", [("time", &times.clock)]),
      Some(Every::Weekday) => self.t_args("words.every.weekday", [("time", &times.clock)]),
      Some(Every::Minutes(minutes)) if minutes > 0 && minutes.is_multiple_of(60) => {
        self.t_count("words.every.hours", whole((minutes / 60).into()))
      }
      Some(Every::Minutes(minutes)) => self.t_count("words.every.minutes", whole(minutes.into())),
    }
  }

  /// For a question: nobody may allow a series that begins later than it sounds.
  pub fn planned_from(&self, times: &Times, now: u64, zone: &TimeZone) -> Arc<str> {
    let often = self.planned(times, now, zone);
    match begins_as_it_sounds(times, now, zone) {
      true => often,
      false => {
        let first = self.at(times.next, now, zone);
        self.t_args("words.every.first", [("often", often), ("first", first)])
      }
    }
  }

  /// `None` for what has no end, or goes only once.
  pub fn planned_end(&self, times: &Times, now: u64, zone: &TimeZone) -> Option<Arc<str>> {
    let end = times.end.as_ref()?;
    let last = self.at(end.last, now, zone);
    Some(self.t_count_args("words.every.end", whole(end.times_left.into()), [("last", last)]))
  }

  /// A day that is over by now, while the question about it stood there, is not taken for today.
  fn at(&self, time: u64, now: u64, zone: &TimeZone) -> Arc<str> {
    let (day, today) = (local(time, zone), local(now, zone));
    match (day.date() - today.date()).get_days() {
      0..=6 => self.over(&AT, time, now, zone),
      _ if day.year() == today.year() => self.on_a_day(AT.later, &day, None),
      _ => self.on_a_day("words.at.later_year", &day, Some(day.year())),
    }
  }
}

fn begins_as_it_sounds(times: &Times, now: u64, zone: &TimeZone) -> bool {
  let (now, first) = (local(now, zone), local(times.next, zone).date());
  let (today, is_over) = (now.date(), *times.clock <= *now.strftime("%H:%M").to_string());
  let from = if is_over {
    today.tomorrow().unwrap_or(today)
  } else {
    today
  };
  let days_until_monday = match from.weekday() {
    Weekday::Saturday => 2,
    Weekday::Sunday => 1,
    _ => 0,
  };
  let days = (first - from).get_days();
  match times.every {
    None => true,
    Some(Every::Day) => days <= 0,
    Some(Every::Weekday) => days <= days_until_monday,
    // One interval from now is true only for the minute in which it was asked.
    Some(Every::Minutes(_)) => false,
  }
}
