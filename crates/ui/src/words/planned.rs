use std::sync::Arc;

use jiff::ZonedDateTime;
use jiff::civil::{Date, DateTime, Weekday};
use jiff::fmt::strtime::BrokenDownTime;
use jiff::tz::TimeZone;
use simpleharness_link::later::{Every, Times};

use super::{MONTHS, local, whole};
use crate::i18n::Words;

/// In another language a day has another form after "on" than after "for", so each has all of its texts.
struct Days {
  /// `None` where nothing is said of a day that is over: that is named by its date then.
  yesterday: Option<&'static str>,
  today: &'static str,
  tomorrow: &'static str,
  from_monday: [&'static str; 7],
  later: &'static str,
  later_year: &'static str,
}

const AT: Days = Days {
  yesterday: None,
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
  later_year: "words.at.later_year",
};

const ON: Days = Days {
  yesterday: None,
  today: "words.on.today",
  tomorrow: "words.on.tomorrow",
  from_monday: [
    "words.on.monday",
    "words.on.tuesday",
    "words.on.wednesday",
    "words.on.thursday",
    "words.on.friday",
    "words.on.saturday",
    "words.on.sunday",
  ],
  later: "words.on.later",
  later_year: "words.on.later_year",
};

const FOR: Days = Days {
  yesterday: Some("words.for.yesterday"),
  today: "words.for.today",
  tomorrow: "words.for.tomorrow",
  from_monday: [
    "words.for.monday",
    "words.for.tuesday",
    "words.for.wednesday",
    "words.for.thursday",
    "words.for.friday",
    "words.for.saturday",
    "words.for.sunday",
  ],
  later: "words.for.later",
  later_year: "words.for.later_year",
};

const SINCE: Days = Days {
  yesterday: Some("words.since.yesterday"),
  // Nothing has begun later than now.
  tomorrow: "words.since.today",
  from_monday: ["words.since.today"; 7],
  today: "words.since.today",
  later: "words.since.later",
  later_year: "words.since.later_year",
};

const AS_OF: Days = Days {
  yesterday: Some("words.as_of.yesterday"),
  // Nobody was seen later than now.
  tomorrow: "words.as_of.today",
  from_monday: ["words.as_of.today"; 7],
  today: "words.as_of.today",
  later: "words.as_of.later",
  later_year: "words.as_of.later_year",
};

const GOES_ON: Days = Days {
  yesterday: None,
  today: "words.goes_on.today",
  tomorrow: "words.goes_on.tomorrow",
  from_monday: [
    "words.goes_on.monday",
    "words.goes_on.tuesday",
    "words.goes_on.wednesday",
    "words.goes_on.thursday",
    "words.goes_on.friday",
    "words.goes_on.saturday",
    "words.goes_on.sunday",
  ],
  later: "words.goes_on.later",
  later_year: "words.goes_on.later_year",
};

const NAME: Days = Days {
  yesterday: None,
  today: "words.day.today",
  tomorrow: "words.day.tomorrow",
  from_monday: WEEKDAYS,
  later: "words.day.later",
  later_year: "words.day.later_year",
};

const WEEKDAYS: [&str; 7] = [
  "words.day.monday",
  "words.day.tuesday",
  "words.day.wednesday",
  "words.day.thursday",
  "words.day.friday",
  "words.day.saturday",
  "words.day.sunday",
];

pub type Values = Vec<(&'static str, String)>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ByClock(DateTime);

impl ByClock {
  /// The form is that of `strptime`. What comes after it is given back.
  pub fn read<'a>(form: &str, said: &'a str) -> Option<(Self, &'a str)> {
    let (read, bytes) = BrokenDownTime::parse_prefix(form, said).ok()?;
    Some((Self(read.to_datetime().ok()?), said.get(bytes..)?))
  }

  /// In milliseconds since 1970.
  pub fn millis(&self, zone: &TimeZone) -> u64 {
    let at = self.0.to_zoned_datetime(zone.clone());
    let at = at.map(|at| at.timestamp().as_millisecond()).unwrap_or_default();
    u64::try_from(at).unwrap_or_default()
  }
}

impl Days {
  fn of(&self, words: &Words, day: Date, today: Date) -> (&'static str, Values) {
    let date = || {
      vec![
        ("day", day.day().to_string()),
        ("month", words.t(MONTHS[day.month() as usize - 1]).to_string()),
      ]
    };
    let weekday = self.from_monday[day.weekday().to_monday_zero_offset() as usize];
    match ((day - today).get_days(), self.yesterday) {
      (0, _) => (self.today, Vec::new()),
      (1, _) => (self.tomorrow, Vec::new()),
      // In a week it is the same day again, which would be taken for today.
      (2..=6, _) | (-6..=-2, Some(_)) => (weekday, Vec::new()),
      (-1, Some(yesterday)) => (yesterday, Vec::new()),
      _ if day.year() == today.year() => (self.later, date()),
      _ => {
        let year = ("year", day.year().to_string());
        (self.later_year, date().into_iter().chain([year]).collect())
      }
    }
  }
}

pub(crate) fn time_of_day(at: &ZonedDateTime) -> String {
  at.strftime("%-H:%M").to_string()
}

fn without_a_zero(clock: &str) -> &str {
  match clock.strip_prefix('0') {
    Some(rest) if !rest.starts_with(':') => rest,
    _ => clock,
  }
}

impl Words {
  pub fn planned(&self, times: &Times, now: u64, zone: &TimeZone) -> Arc<str> {
    let clock = [("time", without_a_zero(&times.clock))];
    match times.every {
      None => self.at(times.next, now, zone),
      Some(Every::Day) => self.t_args("words.every.day", clock),
      Some(Every::Weekday) => self.t_args("words.every.weekday", clock),
      Some(Every::Minutes(minutes)) if minutes > 0 && minutes.is_multiple_of(60) => {
        self.t_count("words.every.hours", whole((minutes / 60).into()))
      }
      Some(Every::Minutes(minutes)) => self.t_count("words.every.minutes", whole(minutes.into())),
    }
  }

  pub fn planned_with_the_next(&self, times: &Times, now: u64, zone: &TimeZone) -> Arc<str> {
    let often = self.planned(times, now, zone);
    let next = match times.every {
      None => return often,
      Some(Every::Day | Every::Weekday) => self.day(&ON, times.next, now, zone),
      Some(Every::Minutes(_)) => {
        let (next, today) = (local(times.next, zone), local(now, zone).date());
        if next.date() == today {
          let values = [("often", &*often), ("time", &time_of_day(&next))];
          return self.t_args("words.every.next_at", values);
        }
        self.at(times.next, now, zone)
      }
    };
    self.t_args("words.every.next", [("often", often), ("next", next)])
  }

  /// By now it can have begun long ago, so whether it begins as it sounds is up to the time when it was planned.
  pub fn planned_with_the_first(&self, times: &Times, planned_at: u64, now: u64, zone: &TimeZone) -> Arc<str> {
    let often = self.planned(times, now, zone);
    if begins_as_it_sounds(times, planned_at, zone) {
      return often;
    }
    let first = self.at(times.next, now, zone);
    self.t_args("words.every.first", [("often", often), ("first", first)])
  }

  /// Nobody may allow a series that begins later than it sounds.
  pub fn goes_on(&self, times: &Times, now: u64, zone: &TimeZone) -> (&'static str, Values) {
    if times.every.is_none() {
      let next = local(times.next, zone);
      let (key, mut values) = GOES_ON.of(self, next.date(), local(now, zone).date());
      values.push(("time", time_of_day(&next)));
      return (key, values);
    }
    let often = ("often", self.planned(times, now, zone).to_string());
    match begins_as_it_sounds(times, now, zone) {
      true => ("words.goes_on.often", vec![often]),
      false => {
        let first = self.at(times.next, now, zone).to_string();
        ("words.goes_on.often_from", vec![often, ("first", first)])
      }
    }
  }

  /// `None` for what has no end, or goes only once.
  pub fn planned_end(&self, times: &Times, now: u64, zone: &TimeZone) -> Option<Arc<str>> {
    let end = times.end.as_ref()?;
    let last = match times.every {
      // It has just been said at which time of the day.
      Some(Every::Day | Every::Weekday) => self.day(&ON, end.last, now, zone),
      _ => self.at(end.last, now, zone),
    };
    Some(self.t_count_args("words.every.end", whole(end.times_left.into()), [("last", last)]))
  }

  /// A day that is over is named by its date, or it would be taken for the next one.
  pub fn at(&self, time: u64, now: u64, zone: &TimeZone) -> Arc<str> {
    self.day_and_time(&AT, time, now, zone)
  }

  pub fn since_time(&self, time: u64, now: u64, zone: &TimeZone) -> Arc<str> {
    self.day_and_time(&SINCE, time.min(now), now, zone)
  }

  pub fn as_of_time(&self, time: u64, now: u64, zone: &TimeZone) -> Arc<str> {
    self.day_and_time(&AS_OF, time.min(now), now, zone)
  }

  pub fn for_time(&self, time: u64, now: u64, zone: &TimeZone) -> Arc<str> {
    self.day_and_time(&FOR, time, now, zone)
  }

  fn day_and_time(&self, days: &Days, time: u64, now: u64, zone: &TimeZone) -> Arc<str> {
    let at = local(time, zone);
    let (key, mut values) = days.of(self, at.date(), local(now, zone).date());
    values.push(("time", time_of_day(&at)));
    self.t_args(key, values)
  }

  fn day(&self, days: &Days, time: u64, now: u64, zone: &TimeZone) -> Arc<str> {
    let (key, values) = days.of(self, local(time, zone).date(), local(now, zone).date());
    self.t_args(key, values)
  }

  pub(crate) fn name_of_day(&self, day: Date, today: Date) -> Arc<str> {
    let (key, values) = NAME.of(self, day, today);
    self.t_args(key, values)
  }

  pub(crate) fn weekday(&self, day: Date) -> Arc<str> {
    self.t(WEEKDAYS[day.weekday().to_monday_zero_offset() as usize])
  }

  /// Always by its date, also where it was yesterday.
  pub fn date_of(&self, time: u64, now: u64, zone: &TimeZone) -> Arc<str> {
    let (day, today) = (local(time, zone).date(), local(now, zone).date());
    if day.year() == today.year() {
      return self.date(day);
    }
    let month = self.t(MONTHS[day.month() as usize - 1]);
    let (day, year) = (day.day().to_string(), day.year().to_string());
    self.t_args(
      "words.day.later_year",
      [("day", &*day), ("month", &month), ("year", &year)],
    )
  }

  pub(crate) fn date(&self, day: Date) -> Arc<str> {
    let month = self.t(MONTHS[day.month() as usize - 1]);
    self.t_args("words.day.later", [("day", &*day.day().to_string()), ("month", &month)])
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
