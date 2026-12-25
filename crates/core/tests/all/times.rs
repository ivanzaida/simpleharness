use jiff::ZonedDateTime;
use jiff::tz::TimeZone;
use simpleharness_core::times::{At, Last, Looked, Rule, Time, Wrong, clock};
use simpleharness_link::later::{End, Every, First, OneOf, When};

const BERLIN: &str = "Europe/Berlin";
const NEW_YORK: &str = "America/New_York";

fn at(said: &str, zone: &str) -> ZonedDateTime {
  let zone = TimeZone::get(zone).unwrap();
  clock(said).unwrap().to_zoned_datetime(zone).unwrap()
}

fn planned(first: &str, every: Option<Every>, now: &ZonedDateTime) -> Result<Rule, Wrong> {
  let first = First::At(first.into());
  Rule::of(&When { first, every }, now)
}

fn in_minutes(minutes: u32, every: Option<Every>, now: &ZonedDateTime) -> Rule {
  let first = First::InMinutes(minutes);
  Rule::of(&When { first, every }, now).unwrap()
}

struct Series {
  rule: Rule,
  done: Option<Time>,
}

impl Series {
  fn new(rule: Rule) -> Self {
    Self { rule, done: None }
  }

  fn look(&mut self, now: &ZonedDateTime) -> Looked {
    let looked = self.rule.look(self.done, now);
    self.done = looked.done;
    looked
  }

  fn next(&self, now: &ZonedDateTime) -> Option<Time> {
    self.rule.look(self.done, now).next
  }

  fn goes(&mut self, from: &ZonedDateTime, count: usize) -> Vec<String> {
    let mut now = from.clone();
    let mut goes = Vec::new();
    while goes.len() < count
      && let Some(next) = self.next(&now)
    {
      now = next.at.to_zoned_datetime(now.time_zone().clone());
      assert_eq!(self.look(&now).due, Some(next));
      goes.push(now.strftime("%a %d %b %H:%M").to_string());
    }
    goes
  }
}

#[test]
fn later_time_that_was_chosen_is_a_day_and_a_time_to_come() {
  let now = at("2026-12-09T14:20", BERLIN);
  for no_time in [
    "",
    "9:00",
    "2026-12-10",
    "2026-12-10T25:00",
    "2026-12-10T09:60",
    "2026-13-01T09:00",
    "2027-02-29T09:00",
    "2026-12-10T09:00:30",
    "2026-12-10T09:00Z",
    "2026-12-10T09:00+01:00",
  ] {
    assert_eq!(
      planned(no_time, None, &now),
      Err(Wrong::NoTime(no_time.into())),
      "{no_time}"
    );
  }
  for over in ["2026-12-09T09:00", "2026-12-09T14:20", "2024-02-29T09:00"] {
    assert!(matches!(planned(over, None, &now), Err(Wrong::Over(_))), "{over}");
  }
  let on_a_leap_day = planned("2028-02-29T09:00", None, &now).unwrap();
  assert_eq!(Series::new(on_a_leap_day).goes(&now, 9), ["Tue 29 Feb 09:00"]);
  assert_eq!(
    planned("2026-12-10T09:00", Some(Every::Minutes(4)), &now),
    Err(Wrong::TooSoon)
  );
  let nothing = Rule::of(
    &When {
      first: First::InMinutes(0),
      every: None,
    },
    &now,
  );
  assert!(nothing.is_err());
}

#[test]
fn later_hour_from_now_goes_on_a_whole_minute() {
  let now = at("2026-12-09T14:20", BERLIN);
  let seconds_later = now.checked_add(jiff::SignedDuration::from_secs(34)).unwrap();
  let rule = in_minutes(60, None, &seconds_later);
  assert_eq!(Series::new(rule).goes(&seconds_later, 9), ["Wed 09 Dec 15:20"]);
}

#[test]
fn later_series_has_the_days_that_were_chosen() {
  let now = at("2026-12-09T14:20", BERLIN);
  let of = |first: &str, every| Series::new(planned(first, Some(every), &now).unwrap()).goes(&now, 4);
  assert_eq!(
    of("2026-12-10T09:00", Every::Weekday),
    [
      "Thu 10 Dec 09:00",
      "Fri 11 Dec 09:00",
      "Mon 14 Dec 09:00",
      "Tue 15 Dec 09:00"
    ]
  );
  assert_eq!(of("2026-12-12T09:00", Every::Weekday)[0], "Mon 14 Dec 09:00");
  assert_eq!(
    of("2026-12-11T09:00", Every::Day)[..3],
    ["Fri 11 Dec 09:00", "Sat 12 Dec 09:00", "Sun 13 Dec 09:00"]
  );
  assert_eq!(
    of("2026-12-09T23:50", Every::Minutes(5)),
    [
      "Wed 09 Dec 23:50",
      "Wed 09 Dec 23:55",
      "Thu 10 Dec 00:00",
      "Thu 10 Dec 00:05"
    ]
  );
  let (now, leap) = (at("2028-02-27T14:20", BERLIN), "2028-02-28T09:00");
  let mut series = Series::new(planned(leap, Some(Every::Day), &now).unwrap());
  assert_eq!(
    series.goes(&now, 3),
    ["Mon 28 Feb 09:00", "Tue 29 Feb 09:00", "Wed 01 Mar 09:00"]
  );
}

#[test]
fn later_nine_o_clock_stays_nine_o_clock_when_summer_time_begins_and_ends() {
  for (begins, days) in [
    ("2027-03-27T10:00", ["Sun 28 Mar 09:00", "Mon 29 Mar 09:00"]),
    ("2027-10-30T10:00", ["Sun 31 Oct 09:00", "Mon 01 Nov 09:00"]),
  ] {
    let now = at(begins, BERLIN);
    let first = format!("{}T09:00", now.date().tomorrow().unwrap());
    let mut series = Series::new(planned(&first, Some(Every::Day), &now).unwrap());
    assert_eq!(series.goes(&now, 2), days);
    let now = at(&begins.replace("10:00", "23:30").replace("-27", "-28"), BERLIN);
    let in_an_hour = in_minutes(60, None, &now).look(None, &now).next.unwrap();
    assert_eq!(in_an_hour.at.duration_since(now.timestamp()).as_mins(), 60);
  }
}

#[test]
fn later_time_that_summer_time_leaves_out_or_brings_twice_goes_once() {
  let now = at("2027-03-27T12:00", BERLIN);
  let mut series = Series::new(planned("2027-03-28T02:30", Some(Every::Day), &now).unwrap());
  let first = series.next(&now).unwrap();
  // It is told as it was chosen, for tomorrow it is that again.
  let times = series.rule.times(&first, now.time_zone());
  assert_eq!((times.clock.as_str(), times.next), ("02:30", first.millis()));
  assert_eq!(series.goes(&now, 2), ["Sun 28 Mar 03:30", "Mon 29 Mar 02:30"]);

  let now = at("2027-10-30T12:00", BERLIN);
  let mut series = Series::new(planned("2027-10-31T02:30", Some(Every::Day), &now).unwrap());
  assert_eq!(series.goes(&now, 2), ["Sun 31 Oct 02:30", "Mon 01 Nov 02:30"]);

  // Every half hour goes on through both, for it counts minutes.
  let now = at("2027-10-31T01:10", BERLIN);
  let mut series = Series::new(planned("2027-10-31T01:30", Some(Every::Minutes(30)), &now).unwrap());
  let goes = series.goes(&now, 6);
  let clocks: Vec<_> = goes.iter().map(|goes| &goes[11..]).collect();
  assert_eq!(clocks, ["01:30", "02:00", "02:30", "02:00", "02:30", "03:00"]);
}

#[test]
fn later_nine_o_clock_is_that_of_the_zone_in_which_one_is() {
  let planned_in = at("2026-12-09T14:20", BERLIN);
  let once = planned("2026-12-10T09:00", None, &planned_in).unwrap();
  let in_new_york = at("2026-12-09T16:00", NEW_YORK);
  assert_eq!(Series::new(once).goes(&in_new_york, 1), ["Thu 10 Dec 09:00"]);

  let in_an_hour = in_minutes(60, None, &planned_in);
  let moved = planned_in.with_time_zone(TimeZone::get(NEW_YORK).unwrap());
  let next = in_an_hour.look(None, &moved).next.unwrap();
  assert_eq!(next.at.duration_since(planned_in.timestamp()).as_mins(), 60);

  let mut daily = Series::new(planned("2026-12-10T09:00", Some(Every::Day), &planned_in).unwrap());
  let nine = at("2026-12-10T09:00", BERLIN);
  assert!(daily.look(&nine).due.is_some());
  // There it is three in the morning of the same day, which has had its message.
  let there = nine.with_time_zone(TimeZone::get(NEW_YORK).unwrap());
  assert_eq!(daily.goes(&there, 1), ["Fri 11 Dec 09:00"]);
  let back = at("2026-12-11T15:30", BERLIN);
  assert_eq!(daily.look(&back).due, None);
  assert_eq!(daily.goes(&back, 1), ["Sat 12 Dec 09:00"]);
}

#[test]
fn later_only_the_last_time_counts_when_nobody_has_looked_for_long() {
  let now = at("2026-12-09T14:20", BERLIN);
  let shown = |time: Option<Time>| time.map(|time| time.clock.strftime("%d %b %H:%M").to_string());
  for (first, every, looks, due, next) in [
    (
      "2026-12-10T09:00",
      Every::Day,
      "2026-12-13T11:00",
      "13 Dec 09:00",
      "14 Dec 09:00",
    ),
    (
      "2026-12-10T09:00",
      Every::Weekday,
      "2026-12-13T11:00",
      "11 Dec 09:00",
      "14 Dec 09:00",
    ),
    (
      "2026-12-09T15:00",
      Every::Minutes(5),
      "2026-12-09T15:58",
      "09 Dec 15:55",
      "09 Dec 16:00",
    ),
    (
      "2026-12-09T15:00",
      Every::Minutes(7),
      "2027-12-09T15:00",
      "09 Dec 14:55",
      "09 Dec 15:02",
    ),
  ] {
    let mut series = Series::new(planned(first, Some(every), &now).unwrap());
    let looks = at(looks, BERLIN);
    let looked = series.look(&looks);
    assert_eq!(
      (shown(looked.due), shown(looked.next)),
      (Some(due.into()), Some(next.into()))
    );
    assert_eq!(series.look(&looks).due, None, "it was due once");
  }
  let mut once = Series::new(planned("2026-12-10T09:00", None, &now).unwrap());
  let looked = once.look(&at("2026-12-13T11:00", BERLIN));
  assert_eq!((shown(looked.due), looked.next), (Some("10 Dec 09:00".into()), None));
}

#[test]
fn later_clock_that_is_set_brings_nothing_twice_and_stops_nothing() {
  let now = at("2026-12-09T14:20", BERLIN);
  let nine = at("2026-12-10T09:00", BERLIN);
  let of = |first: &str, every| Series::new(planned(first, Some(every), &now).unwrap());

  let mut daily = of("2026-12-10T09:00", Every::Day);
  assert!(daily.look(&nine).due.is_some());
  let set_right = nine.checked_sub(jiff::SignedDuration::from_secs(2)).unwrap();
  assert_eq!(daily.goes(&set_right, 1), ["Fri 11 Dec 09:00"]);

  // The battery was empty, and the clock went from 2031.
  for (first, every, set_to, next) in [
    ("2026-12-10T09:00", Every::Day, "2026-12-15T08:00", "Tue 15 Dec 09:00"),
    ("2026-12-10T09:00", Every::Day, "2026-12-15T10:00", "Wed 16 Dec 09:00"),
    (
      "2026-12-10T09:00",
      Every::Weekday,
      "2026-12-18T10:00",
      "Mon 21 Dec 09:00",
    ),
    (
      "2026-12-09T15:00",
      Every::Minutes(30),
      "2026-12-15T08:10",
      "Tue 15 Dec 08:40",
    ),
  ] {
    let mut series = of(first, every);
    assert!(series.look(&at("2031-05-05T12:00", BERLIN)).due.is_some());
    let set_to = at(set_to, BERLIN);
    assert_eq!(series.look(&set_to).due, None, "{first}");
    assert_eq!(series.goes(&set_to, 1), [next]);
  }
}

#[test]
fn later_series_ends_with_the_time_that_was_named() {
  let now = at("2026-12-09T14:20", BERLIN);
  let zone = now.time_zone();
  let week = now.checked_add(jiff::SignedDuration::from_hours(7 * 24)).unwrap();
  let weekdays = planned("2026-12-10T09:00", Some(Every::Weekday), &now).unwrap();
  let rule = weekdays
    .clone()
    .ending(Last::At(At::Moment(week.timestamp())), zone)
    .unwrap();
  let last = at("2026-12-16T09:00", BERLIN);
  let next = rule.look(None, &now).next.unwrap();
  let end = End {
    last: last.timestamp().as_millisecond() as u64,
    times_left: 5,
  };
  assert_eq!(rule.times(&next, zone).end, Some(end));
  let goes = Series::new(rule.clone()).goes(&now, 9);
  assert_eq!((goes.len(), goes[4].as_str()), (5, "Wed 16 Dec 09:00"));
  let on_time = weekdays
    .clone()
    .ending(Last::At(At::Clock(clock("2026-12-16T09:00").unwrap())), zone);
  assert_eq!(Series::new(on_time.unwrap()).goes(&now, 9).len(), 5);
  let five_times = weekdays.clone().ending(Last::After { times: 5 }, zone).unwrap();
  assert_eq!(Series::new(five_times).goes(&now, 9), goes);
  // What was missed is one of them, so that the last one stays the last one.
  let mut series = Series::new(rule);
  series.look(&at("2026-12-14T12:00", BERLIN));
  assert_eq!(series.goes(&at("2026-12-14T12:00", BERLIN), 9).len(), 2);

  let half_hours = in_minutes(30, Some(Every::Minutes(30)), &now);
  let six = half_hours.ending(Last::After { times: 6 }, zone).unwrap();
  let next = six.look(None, &now).next.unwrap();
  let end = six.times(&next, zone).end.unwrap();
  let last = at("2026-12-09T17:20", BERLIN).timestamp().as_millisecond() as u64;
  assert_eq!((end.times_left, end.last), (6, last));
  let looked = six.look(None, &at("2026-12-09T20:00", BERLIN));
  assert_eq!(looked.due.map(|due| due.millis()), Some(last));
  assert_eq!(looked.next, None);

  let before = At::Clock(clock("2026-12-10T08:00").unwrap());
  assert_eq!(weekdays.clone().ending(Last::At(before), zone), Err(Wrong::Never));
  assert_eq!(weekdays.ending(Last::After { times: 0 }, zone), Err(Wrong::Never));
}

#[test]
fn later_time_is_one_of_all_that_were_planned() {
  let now = at("2026-12-09T14:20", BERLIN);
  let zone = now.time_zone();
  let one_of = |rule: &Rule, said: &str| {
    let due = rule.look(None, &at(said, BERLIN)).due.unwrap();
    rule.one_of(&due, zone)
  };
  let of = |number, all| Some(OneOf { number, all });
  let weekdays = planned("2026-12-10T09:00", Some(Every::Weekday), &now).unwrap();
  assert_eq!(one_of(&weekdays, "2026-12-14T09:00"), None, "it has no end");
  let ending = |rule: &Rule, times| rule.clone().ending(Last::After { times }, zone).unwrap();
  let five = ending(&weekdays, 5);
  for (said, number) in [
    ("2026-12-10T09:00", 1),
    ("2026-12-14T09:03", 3),
    // Those before it were missed.
    ("2027-01-10T09:00", 5),
  ] {
    assert_eq!(one_of(&five, said), of(number, 5), "{said}");
  }
  let often = in_minutes(5, Some(Every::Minutes(5)), &now);
  assert_eq!(one_of(&ending(&often, 2016), "2026-12-09T15:20"), of(12, 2016));
  assert_eq!(
    one_of(&ending(&often, 1), "2026-12-09T15:20"),
    None,
    "it does not repeat"
  );
  assert_eq!(one_of(&in_minutes(60, None, &now), "2026-12-09T15:20"), None);
}

#[test]
fn later_rule_is_read_as_it_was_kept() {
  let now = at("2026-12-09T14:20", BERLIN);
  let zone = now.time_zone();
  for rule in [
    in_minutes(60, None, &now),
    planned("2026-12-10T09:00", Some(Every::Weekday), &now).unwrap(),
    in_minutes(30, Some(Every::Minutes(30)), &now)
      .ending(Last::After { times: 6 }, zone)
      .unwrap(),
  ] {
    let kept = serde_json::to_string(&rule).unwrap();
    assert_eq!(serde_json::from_str::<Rule>(&kept).unwrap(), rule, "{kept}");
    let next = rule.look(None, &now).next;
    let kept = serde_json::to_string(&next).unwrap();
    assert_eq!(serde_json::from_str::<Option<Time>>(&kept).unwrap(), next, "{kept}");
  }
}
