use std::fmt::Display;
use std::str::FromStr;

use jiff::civil::{Date, DateTime, Time as TimeOfDay, Weekday};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ZonedDateTime};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use simpleharness_link::later::{End, Every, First, OneOf, Times, When};
use simpleharness_link::told;
use simpleharness_link::told::Told;

pub const LATE: SignedDuration = SignedDuration::from_mins(10);
/// A clock that is set right by a few seconds or minutes must not bring the same time twice.
const SET_BACK: SignedDuration = SignedDuration::from_hours(1);
pub const LEAST_MINUTES: u32 = 5;
pub const MOST_MINUTES: u32 = 366 * 24 * 60;

/// What was planned for 9:00 goes at 9:00 in another zone too. What was planned for "in an hour" goes in an hour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum At {
  Clock(#[serde(with = "as_text")] DateTime),
  Moment(#[serde(with = "as_text")] Timestamp),
}

impl At {
  /// A time that summer time leaves out is as much later, and of one that comes twice it is the first.
  fn time(self, zone: &TimeZone) -> Option<Time> {
    match self {
      Self::Clock(clock) => {
        let at = clock.to_zoned_datetime(zone.clone()).ok()?.timestamp();
        Some(Time { at, clock })
      }
      Self::Moment(at) => {
        let clock = at.to_zoned_datetime(zone.clone()).datetime();
        Some(Time { at, clock })
      }
    }
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Time {
  #[serde(with = "as_text")]
  pub at: Timestamp,
  /// What was chosen, also on a day on which the clock never says so.
  #[serde(with = "as_text")]
  pub clock: DateTime,
}

impl Time {
  pub fn millis(&self) -> u64 {
    millis(self.at)
  }
}

pub fn millis(at: Timestamp) -> u64 {
  u64::try_from(at.as_millisecond()).unwrap_or(0)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
  first: At,
  #[serde(default)]
  every: Option<Every>,
  /// The last time can be at this one.
  #[serde(default)]
  until: Option<At>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Looked {
  pub due: Option<Time>,
  pub done: Option<Time>,
  pub next: Option<Time>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wrong {
  NoTime(String),
  Over(Time),
  TooSoon,
  TooFar,
  Never,
}

impl Wrong {
  pub fn told(&self) -> Told {
    match self {
      Self::NoTime(said) => told!("later.no_time", time = said),
      Self::Over(_) => told!("later.over"),
      Self::TooSoon => told!("later.too_often", count = u64::from(LEAST_MINUTES)),
      Self::TooFar => told!("later.too_far"),
      Self::Never => told!("later.never"),
    }
  }
}

pub enum Last {
  At(At),
  After { times: u32 },
}

impl Rule {
  pub fn of(when: &When, now: &ZonedDateTime) -> Result<Self, Wrong> {
    let first = match &when.first {
      First::InMinutes(0) => return Err(Wrong::NoTime("0".into())),
      First::InMinutes(minutes) => At::Moment(later(whole_minute(now), *minutes)?),
      First::At(said) => At::Clock(clock(said).ok_or_else(|| Wrong::NoTime(said.clone()))?),
    };
    Self::beginning(first, when.every, now)
  }

  pub fn beginning(first: At, every: Option<Every>, now: &ZonedDateTime) -> Result<Self, Wrong> {
    match every {
      Some(Every::Minutes(..LEAST_MINUTES)) => return Err(Wrong::TooSoon),
      Some(Every::Minutes(minutes)) if minutes > MOST_MINUTES => return Err(Wrong::TooFar),
      _ => {}
    }
    let zone = now.time_zone();
    let first = match every {
      Some(Every::Day | Every::Weekday) => At::Clock(first.time(zone).ok_or(Wrong::TooFar)?.clock),
      Some(Every::Minutes(_)) | None => first,
    };
    let rule = Self {
      first,
      every,
      until: None,
    };
    let begins = rule.after(None, zone).ok_or(Wrong::TooFar)?;
    match begins.at <= now.timestamp() {
      true => Err(Wrong::Over(begins)),
      false => Ok(rule),
    }
  }

  pub fn ending(mut self, last: Last, zone: &TimeZone) -> Result<Self, Wrong> {
    self.until = Some(match last {
      Last::At(until) => until,
      Last::After { times } => {
        let mut time = None;
        for _ in 0..times {
          time = Some(self.after(time.as_ref(), zone).ok_or(Wrong::TooFar)?);
        }
        let time = time.ok_or(Wrong::Never)?;
        match self.first {
          At::Clock(_) if !matches!(self.every, Some(Every::Minutes(_))) => At::Clock(time.clock),
          _ => At::Moment(time.at),
        }
      }
    });
    self.after(None, zone).ok_or(Wrong::Never)?;
    Ok(self)
  }

  pub fn repeats(&self) -> bool {
    self.every.is_some()
  }

  pub fn begun(&self, now: &ZonedDateTime) -> Option<(Option<Time>, Time)> {
    let Looked { done, next, .. } = self.look(None, now);
    Some((done, next?))
  }

  pub fn look(&self, done: Option<Time>, now: &ZonedDateTime) -> Looked {
    let zone = now.time_zone();
    let mut done = match done {
      Some(done) if done.at.duration_since(now.timestamp()) > SET_BACK => Some(self.just_before(now)),
      done => done,
    };
    let (mut due, mut next) = (None, self.after(done.as_ref(), zone));
    while let Some(time) = next.filter(|next| next.at <= now.timestamp()) {
      let (time, _) = self.latest(time, now.timestamp(), zone);
      (due, done) = (Some(time), Some(time));
      next = self.after(Some(&time), zone);
    }
    Looked { due, done, next }
  }

  /// For a clock that was days ahead: what it has said since is no longer true.
  fn just_before(&self, now: &ZonedDateTime) -> Time {
    let (at, today) = (now.timestamp(), now.datetime());
    let At::Clock(first) = self.first else {
      return Time { at, clock: today };
    };
    let is_over = first.time() <= today.time();
    let day = if is_over { today.date() } else { before(today.date()) };
    Time {
      at,
      clock: day.to_datetime(first.time()),
    }
  }

  fn after(&self, last: Option<&Time>, zone: &TimeZone) -> Option<Time> {
    let time = match (last, self.every) {
      (None, None | Some(Every::Day | Every::Minutes(_))) => self.first.time(zone),
      (None, Some(Every::Weekday)) => on_a_day(from_monday_to_friday(self.date())?, self.time_of_day(), zone),
      (Some(_), None) => None,
      (Some(last), Some(Every::Day)) => {
        let day = last.clock.date().tomorrow().ok()?.max(self.date());
        on_a_day(day, self.time_of_day(), zone)
      }
      (Some(last), Some(Every::Weekday)) => {
        let day = last.clock.date().tomorrow().ok()?.max(self.date());
        on_a_day(from_monday_to_friday(day)?, self.time_of_day(), zone)
      }
      (Some(last), Some(Every::Minutes(minutes))) => At::Moment(later(last.at, minutes).ok()?).time(zone),
    }?;
    let is_over = |until: At| until.time(zone).is_none_or(|until| time.at > until.at);
    (!self.until.is_some_and(is_over)).then_some(time)
  }

  /// Every five minutes over a year is not counted one by one.
  fn latest(&self, time: Time, to: Timestamp, zone: &TimeZone) -> (Time, u32) {
    let Some(Every::Minutes(minutes)) = self.every else {
      return (time, 0);
    };
    let until = self.until.and_then(|until| until.time(zone));
    let to = until.map_or(to, |until| until.at.min(to));
    let steps = to.duration_since(time.at).as_mins() / i64::from(minutes);
    let on = SignedDuration::from_mins(steps * i64::from(minutes));
    let latest = time.at.checked_add(on).ok().and_then(|at| At::Moment(at).time(zone));
    match latest {
      Some(latest) => (latest, u32::try_from(steps).unwrap_or(u32::MAX)),
      None => (time, 0),
    }
  }

  fn clock(&self) -> Option<DateTime> {
    match self.first {
      At::Clock(clock) => Some(clock),
      At::Moment(_) => None,
    }
  }

  fn date(&self) -> Date {
    self.clock().unwrap_or_default().date()
  }

  fn time_of_day(&self) -> TimeOfDay {
    self.clock().unwrap_or_default().time()
  }

  /// `None` for what has no end, or goes only once.
  pub fn one_of(&self, time: &Time, zone: &TimeZone) -> Option<OneOf> {
    let all = self.times(&self.after(None, zone)?, zone).end?.times_left;
    let left = self.times(time, zone).end?.times_left;
    // The person can have come to another time zone since then, where the series has other times.
    let number = (all + 1).saturating_sub(left).max(1);
    (all > 1).then_some(OneOf { number, all })
  }

  pub fn times(&self, next: &Time, zone: &TimeZone) -> Times {
    let clock = match self.every {
      Some(Every::Day | Every::Weekday) => self.time_of_day(),
      Some(Every::Minutes(_)) | None => next.clock.time(),
    };
    let end = self.until.filter(|_| self.repeats()).map(|_| {
      let (mut last, steps) = self.latest(*next, Timestamp::MAX, zone);
      let mut times_left = steps + 1;
      while let Some(time) = self.after(Some(&last), zone) {
        (last, times_left) = (time, times_left + 1);
      }
      End {
        last: last.millis(),
        times_left,
      }
    });
    Times {
      next: next.millis(),
      every: self.every,
      clock: clock.strftime("%H:%M").to_string(),
      end,
    }
  }
}

fn on_a_day(day: Date, time: TimeOfDay, zone: &TimeZone) -> Option<Time> {
  At::Clock(day.to_datetime(time)).time(zone)
}

fn from_monday_to_friday(day: Date) -> Option<Date> {
  let days_until_monday = match day.weekday() {
    Weekday::Saturday => 2,
    Weekday::Sunday => 1,
    _ => 0,
  };
  day.checked_add(SignedDuration::from_hours(24 * days_until_monday)).ok()
}

fn before(day: Date) -> Date {
  day.yesterday().unwrap_or(day)
}

fn later(at: Timestamp, minutes: u32) -> Result<Timestamp, Wrong> {
  if minutes > MOST_MINUTES {
    return Err(Wrong::TooFar);
  }
  let later = at.checked_add(SignedDuration::from_mins(minutes.into()));
  later.map_err(|_| Wrong::TooFar)
}

/// The rows say a time without its seconds, so it also goes without them.
pub fn whole_minute(now: &ZonedDateTime) -> Timestamp {
  let since = now.timestamp().as_second().rem_euclid(60);
  let at = Timestamp::from_second(now.timestamp().as_second() - since);
  at.unwrap_or(now.timestamp())
}

pub fn clock(said: &str) -> Option<DateTime> {
  DateTime::strptime("%Y-%m-%dT%H:%M", said).ok()
}

mod as_text {
  use super::*;

  pub fn serialize<S: Serializer>(value: &impl Display, to: S) -> Result<S::Ok, S::Error> {
    to.collect_str(value)
  }

  pub fn deserialize<'de, D: Deserializer<'de>, T: FromStr<Err: Display>>(from: D) -> Result<T, D::Error> {
    String::deserialize(from)?.parse().map_err(de::Error::custom)
  }
}
