use std::cmp::Ordering;

use jiff::ZonedDateTime;
use jiff::civil::{Date, Time, Weekday};
use simpleharness_link::later::{Every, First, Times, When};

use crate::words::local;

pub const USUAL: Time = Time::constant(9, 0, 0, 0);
const FIVE: i16 = 5;
const MINUTES_OF_A_DAY: i16 = 24 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
  pub day: Date,
  /// What the clock says then, also on the day on which summer time leaves that out: the runner sends it as much later.
  pub time: Time,
  pub every: Option<Every>,
}

impl Choice {
  pub fn begins_with(times: Option<&Times>, now: &ZonedDateTime) -> Self {
    let Some(times) = times else {
      return Self {
        day: now.date().tomorrow().unwrap_or(now.date()),
        time: USUAL,
        every: None,
      };
    };
    let next = local(times.next, now.time_zone());
    Self {
      day: next.date(),
      time: Time::strptime("%H:%M", &times.clock).unwrap_or(next.time()),
      every: times.every,
    }
  }

  pub fn when(self) -> When {
    When {
      first: at(self.day, self.time),
      every: self.every,
    }
  }

  fn first_day(self) -> Date {
    let is_put_off = self.every == Some(Every::Weekday);
    let days = match self.day.weekday() {
      Weekday::Saturday if is_put_off => 2,
      Weekday::Sunday if is_put_off => 1,
      _ => 0,
    };
    self.day.checked_add(jiff::Span::new().days(days)).unwrap_or(self.day)
  }

  pub fn is_over(self, now: &ZonedDateTime) -> bool {
    let clock = self.first_day().to_datetime(self.time);
    let begins = clock.to_zoned_datetime(now.time_zone().clone());
    begins.is_ok_and(|begins| begins.timestamp() <= now.timestamp())
  }

  /// Of a minute that comes twice on this day the first one counts, so in the second hour all of both is over.
  pub fn first_to_come(self, now: &ZonedDateTime) -> Option<Time> {
    let from = match self.first_day().cmp(&now.date()) {
      Ordering::Less => MINUTES_OF_A_DAY,
      Ordering::Equal => i16::from(now.hour()) * 60 + i16::from(now.minute()) + 1,
      Ordering::Greater => 0,
    };
    let mut to_come = (from..MINUTES_OF_A_DAY).map(|minute| self.at_minute(minute));
    to_come.find(|choice| !choice.is_over(now)).map(|choice| choice.time)
  }

  /// It is none that summer time leaves out, for nobody has chosen that one.
  pub fn next_five(self, now: &ZonedDateTime) -> Option<Time> {
    let first = self.first_to_come(now)?;
    let fives = (0..MINUTES_OF_A_DAY / FIVE).map(|five| self.at_minute(five * FIVE).time);
    let mut fives = fives.filter(|time| *time >= first);
    fives.find(|time| {
      let clock = self.day.to_datetime(*time);
      let there = clock.to_zoned_datetime(now.time_zone().clone());
      there.is_ok_and(|there| there.datetime() == clock)
    })
  }

  pub fn or_the_next_five(self, now: &ZonedDateTime) -> Self {
    let next = self.is_over(now).then(|| self.next_five(now)).flatten();
    Self {
      time: next.unwrap_or(self.time),
      ..self
    }
  }

  fn at_minute(self, minute: i16) -> Self {
    let part = |number: i16| i8::try_from(number).unwrap_or_default();
    Self {
      time: Time::constant(part(minute / 60), part(minute % 60), 0, 0),
      ..self
    }
  }
}

pub fn at(day: Date, time: Time) -> First {
  First::At(day.to_datetime(time).strftime("%Y-%m-%dT%H:%M").to_string())
}

pub fn written(time: Time) -> String {
  time.strftime("%-H:%M").to_string()
}

#[cfg(test)]
mod tests {
  use jiff::tz::TimeZone;

  use super::*;

  fn now(said: &str) -> ZonedDateTime {
    said.parse().unwrap()
  }

  fn choice(day: &str, time: &str, every: Option<Every>) -> Choice {
    Choice {
      day: day.parse().unwrap(),
      time: time.parse().unwrap(),
      every,
    }
  }

  fn next(now: &ZonedDateTime) -> Option<String> {
    let today = Choice {
      day: now.date(),
      ..choice("2026-01-01", "00:00", None)
    };
    today.next_five(now).map(written)
  }

  #[test]
  fn send_later_moves_to_the_next_five_minutes_that_are_still_to_come() {
    for (said, expected) in [
      ("2026-12-09T14:20:00[Europe/Berlin]", Some("14:25")),
      ("2026-12-09T14:19:59[Europe/Berlin]", Some("14:20")),
      ("2026-12-09T14:21:30[Europe/Berlin]", Some("14:25")),
      ("2026-12-09T14:55:00[Europe/Berlin]", Some("15:00")),
      ("2026-12-09T23:54:59[Europe/Berlin]", Some("23:55")),
      ("2026-12-09T23:55:00[Europe/Berlin]", None),
      ("2026-12-09T23:59:59[Europe/Berlin]", None),
      ("2026-12-09T00:00:00[Europe/Berlin]", Some("0:05")),
    ] {
      assert_eq!(next(&now(said)).as_deref(), expected, "{said}");
    }
    let now = now("2026-12-09T14:20:00[Europe/Berlin]");
    let moved = |day, time| written(choice(day, time, None).or_the_next_five(&now).time);
    assert_eq!(moved("2026-12-09", "09:00"), "14:25");
    assert_eq!(moved("2026-12-09", "14:21"), "14:21");
    assert_eq!(moved("2026-12-10", "09:00"), "9:00");
    assert_eq!(moved("2026-12-08", "09:00"), "9:00", "of that day nothing is to come");
  }

  #[test]
  fn send_later_knows_the_nights_on_which_the_clock_is_changed() {
    // 2:00 to 3:00 is left out.
    assert_eq!(
      next(&now("2026-03-29T01:56:00[Europe/Berlin]")).as_deref(),
      Some("3:00")
    );
    assert_eq!(
      next(&now("2026-03-29T03:10:00[Europe/Berlin]")).as_deref(),
      Some("3:15"),
      "2:30 would go at 3:30, but no clock says that any more"
    );
    let left_out = choice("2026-03-29", "02:30", None);
    let evening = now("2026-03-28T22:00:00[Europe/Berlin]");
    assert_eq!(left_out.or_the_next_five(&evening), left_out, "it is what one chose");
    let first = First::At("2026-03-29T02:30".to_owned());
    assert_eq!(left_out.when().first, first);

    // 2:00 to 3:00 comes twice, and +02:00 is the first of them.
    let first = now("2026-10-25T02:10:00+02:00[Europe/Berlin]");
    let second = now("2026-10-25T02:10:00+01:00[Europe/Berlin]");
    assert_eq!(next(&first).as_deref(), Some("2:15"));
    assert_eq!(next(&second).as_deref(), Some("3:00"));
    let twice = choice("2026-10-25", "02:30", None);
    assert!(!twice.is_over(&first) && twice.is_over(&second));
    assert_eq!(twice.or_the_next_five(&first), twice);
  }

  #[test]
  fn send_later_puts_a_weekday_off_until_monday() {
    let saturday = now("2026-12-12T14:20:00[Europe/Berlin]");
    let weekdays = choice("2026-12-12", "09:00", Some(Every::Weekday));
    assert!(!weekdays.is_over(&saturday));
    assert!(weekdays.is_over(&now("2026-12-14T09:00:00[Europe/Berlin]")));
    assert!(choice("2026-12-12", "09:00", Some(Every::Day)).is_over(&saturday));
    assert_eq!(weekdays.first_to_come(&saturday), Some(Time::midnight()));
  }

  #[test]
  fn send_later_begins_with_what_was_chosen_and_not_with_when_it_goes() {
    let zone = TimeZone::get("Europe/Berlin").unwrap();
    let now = now("2026-03-28T22:00:00[Europe/Berlin]");
    let goes = now
      .date()
      .tomorrow()
      .unwrap()
      .at(3, 30, 0, 0)
      .to_zoned_datetime(zone)
      .unwrap();
    let times = Times {
      next: goes.timestamp().as_millisecond().try_into().unwrap(),
      every: Some(Every::Day),
      clock: "02:30".to_owned(),
      end: None,
    };
    let begins = Choice::begins_with(Some(&times), &now);
    assert_eq!(begins, choice("2026-03-29", "02:30", Some(Every::Day)));
  }
}
