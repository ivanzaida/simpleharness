mod account;
mod card;
mod lines;

use lurq::layout::quad::{Quad, QuadContent};
use simpleharness_ui::screen::{self, time};
use simpleharness_ui::usage::{Allowance, Balance, Credits, ExtraUsage, Limit, Money};

use crate::controls::Paper;
use crate::support::Screen;
use crate::words::english;

const MINUTE: u64 = 60_000;
const DAY: u64 = 24 * 60 * MINUTE;
const FIVE_HOURS: u64 = 300;
const WEEK: u64 = 7 * 24 * 60;

fn limit(minutes: u64, percent_used: u64) -> Limit {
  Limit {
    minutes: Some(minutes),
    only_for: None,
    percent_used: Some(percent_used),
    resets_at: None,
  }
}

fn money(millionths: i64, currency_code: &str) -> Money {
  Money {
    millionths,
    currency_code: currency_code.into(),
  }
}

fn dollars(cents: i64) -> Money {
  money(cents * 10_000, "USD")
}

fn resets(minutes: u64, percent_used: u64, at: &str) -> Allowance {
  Allowance::Limit(Limit {
    resets_at: Some(time(at)),
    ..limit(minutes, percent_used)
  })
}

fn extra(spent: i64, of: i64) -> Allowance {
  Allowance::ExtraUsage(ExtraUsage {
    spent: dollars(spent),
    of: Some(dollars(of)),
  })
}

/// Without the symbols, which are letters of a font of their own.
fn says(screen: &Screen, id: &str) -> String {
  let is_symbol = |char| ('\u{e000}'..='\u{f8ff}').contains(&char);
  let text = screen.text(id).replace(is_symbol, "");
  text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[track_caller]
fn last_ink(paper: &mut Paper, id: &str) -> [u8; 3] {
  let row = paper.bounds(id);
  let inks = paper.read().inks.into_iter();
  let inside =
    inks.filter(|(x, y, _)| (row.x..row.x + row.width).contains(x) && (row.y..row.y + row.height).contains(y));
  let last = inside.max_by(|one, other| one.0.total_cmp(&other.0));
  last.map(|(_, _, color)| color).unwrap()
}

#[track_caller]
fn is_whole_in(screen: &mut Screen, id: &str, part: &str) {
  let room = screen.bounds(id);
  let quads = screen.painted();
  let is_it = |quad: &&Quad| {
    let is_in_it = (room.y..room.y + room.height).contains(&(quad.y + quad.height / 2.0));
    is_in_it && matches!(&quad.content, QuadContent::Text { text, .. } if text.ends_with(part))
  };
  let quad = quads
    .iter()
    .find(is_it)
    .unwrap_or_else(|| panic!("{part} is not whole in {id}"));
  let (ends, room_ends) = (quad.x + quad.width, room.x + room.width);
  assert!(
    quad.x >= room.x && ends <= room_ends + 0.5,
    "{part} goes from {} to {ends} of {} to {room_ends}",
    quad.x,
    room.x
  );
}

fn of_model(model: &str, limit: Limit) -> Allowance {
  Allowance::Limit(Limit {
    only_for: Some(model.into()),
    ..limit
  })
}

fn balance(left: Money) -> Allowance {
  Allowance::Balance(Balance {
    left,
    paid_in: None,
    given: None,
  })
}

#[test]
fn usage_says_when_it_was_updated_and_after_a_week_the_day() {
  let (thursday, zone, says) = (screen::now(), screen::zone(), english());
  for (past, whole) in [
    (0, "Updated just now."),
    (MINUTE - 1, "Updated just now."),
    (MINUTE, "Updated 1 minute ago."),
    (59 * MINUTE, "Updated 59 minutes ago."),
    (60 * MINUTE, "Updated 1 hour ago."),
    (DAY - 1, "Updated 23 hours ago."),
    (DAY, "Updated 1 day ago."),
    (7 * DAY - 1, "Updated 6 days ago."),
    (7 * DAY, "Updated on 5 March."),
    (100 * DAY, "Updated on 2 December 2025."),
  ] {
    assert_eq!(&*says.updated(thursday - past, thursday, &zone), whole, "{past}");
  }
  let ahead = says.updated(thursday + DAY, thursday, &zone);
  assert_eq!(&*ahead, "Updated just now.", "the clock of the runner is ahead");
}

#[test]
fn usage_says_when_a_limit_resets() {
  let (thursday, zone, says) = (screen::now(), screen::zone(), english());
  for (at, whole, short) in [
    ("2026-03-12 16:40", "resets at 16:40", "resets at 16:40"),
    ("2026-03-12 23:59", "resets at 23:59", "resets at 23:59"),
    ("2026-03-13 00:00", "resets tomorrow at 00:00", "resets Fri at 00:00"),
    ("2026-03-13 09:00", "resets tomorrow at 09:00", "resets Fri at 09:00"),
    ("2026-03-14 09:00", "resets on Saturday at 09:00", "resets Sat at 09:00"),
    ("2026-03-15 13:30", "resets on Sunday at 13:30", "resets Sun at 13:30"),
    ("2026-03-16 09:00", "resets on Monday at 09:00", "resets Mon at 09:00"),
    ("2026-03-17 09:00", "resets on Tuesday at 09:00", "resets Tue at 09:00"),
    (
      "2026-03-18 01:00",
      "resets on Wednesday at 01:00",
      "resets Wed at 01:00",
    ),
    ("2026-03-19 09:00", "resets on 19 March at 09:00", "resets 19 Mar"),
    ("2026-03-21 09:00", "resets on 21 March at 09:00", "resets 21 Mar"),
    ("2027-01-04 09:00", "resets on 4 January at 09:00", "resets 4 Jan"),
  ] {
    let at = time(at);
    assert_eq!(&*says.resets(at, thursday, &zone), whole);
    assert_eq!(&*says.resets_short(at, thursday, &zone), short);
  }
  for past in [0, MINUTE, 3 * DAY, thursday] {
    assert_eq!(
      &*says.resets(thursday - past, thursday, &zone),
      "has reset since",
      "{past}"
    );
    assert_eq!(
      &*says.resets_short(thursday - past, thursday, &zone),
      "has reset since",
      "{past}"
    );
  }
}

#[test]
fn usage_names_every_day_and_month_in_its_short_form() {
  let (thursday, zone, says) = (screen::now(), screen::zone(), english());
  for days in 1..370 {
    let at = thursday + days * DAY;
    let day = jiff::Timestamp::from_millisecond(at as i64).unwrap();
    let day = day.to_zoned_datetime(zone.clone());
    let (whole, short) = match days {
      1 => ("tomorrow at %H:%M", "%a at %H:%M"),
      2..7 => ("on %A at %H:%M", "%a at %H:%M"),
      _ => ("on %-d %B at %H:%M", "%-d %b"),
    };
    assert_eq!(
      *says.resets(at, thursday, &zone),
      format!("resets {}", day.strftime(whole))
    );
    assert_eq!(
      *says.resets_short(at, thursday, &zone),
      format!("resets {}", day.strftime(short))
    );
  }
}

#[test]
fn usage_calls_a_limit_by_its_length() {
  let says = english();
  for (minutes, name) in [
    (None, "Limit"),
    (Some(0), "Limit"),
    (Some(1), "1 minute"),
    (Some(90), "90 minutes"),
    (Some(60), "1 hour"),
    (Some(300), "5 hours"),
    (Some(24 * 60), "Day"),
    (Some(3 * 24 * 60), "3 days"),
    (Some(7 * 24 * 60), "Week"),
    (Some(28 * 24 * 60), "Month"),
    (Some(30 * 24 * 60), "Month"),
    (Some(31 * 24 * 60), "Month"),
    (Some(365 * 24 * 60), "365 days"),
  ] {
    let limit = Limit { minutes, ..limit(0, 0) };
    assert_eq!(&*says.allowance(&Allowance::Limit(limit.clone())), name);
    let of_model = Allowance::Limit(Limit {
      only_for: Some("Fable".into()),
      ..limit
    });
    assert_eq!(*says.allowance(&of_model), format!("{name}, Fable"));
  }
  let strange = Allowance::Limit(Limit {
    only_for: Some("Fa\u{202e}ble\nand more".into()),
    ..limit(300, 0)
  });
  let name = says.allowance(&strange);
  assert!(!name.contains(['\n', '\u{202e}']), "{name}");
}

#[test]
fn usage_says_how_much_is_used_or_left() {
  let says = english();
  let of_limit = |percent_used| {
    let limit = Limit {
      percent_used,
      ..limit(300, 0)
    };
    says.used_or_left(&Allowance::Limit(limit))
  };
  for (percent, said) in [
    (Some(0), "0% used"),
    (Some(46), "46% used"),
    (Some(99), "99% used"),
    (Some(100), "100% used"),
    (Some(130), "100% used"),
    (None, "not known"),
  ] {
    assert_eq!(&*of_limit(percent), said);
  }
  let extra = |spent, of: Option<i64>| {
    let extra = ExtraUsage {
      spent: money(spent, "USD"),
      of: of.map(|of| money(of, "USD")),
    };
    says.used_or_left(&Allowance::ExtraUsage(extra))
  };
  assert_eq!(&*extra(3_200_000, Some(20_000_000)), "$16.80 left");
  assert_eq!(&*extra(20_000_000, Some(20_000_000)), "$0.00 left");
  assert_eq!(&*extra(21_500_000, Some(20_000_000)), "−$1.50 left");
  assert_eq!(&*extra(3_200_000, None), "$3.20 spent");
  assert_eq!(&*says.used_or_left(&balance(money(8_420_000, "USD"))), "$8.42 left");
  for (credits, said) in [
    (Credits::Left(0), "0 left"),
    (Credits::Left(587), "587 left"),
    (Credits::Left(12_500), "12,500 left"),
    (Credits::Unlimited, "unlimited"),
  ] {
    assert_eq!(&*says.used_or_left(&Allowance::Credits(credits)), said);
  }
}

#[test]
fn usage_of_money_is_never_said_to_be_more_than_it_is() {
  let says = english();
  for (millionths, currency, said) in [
    (8_420_000, "USD", "$8.42 left"),
    (8_429_999, "USD", "$8.42 left"),
    (56_100_000, "CNY", "¥56.10 left"),
    (56_100_000, "cny", "¥56.10 left"),
    (8_420_000, "EUR", "8.42 EUR left"),
    (8_420_000, "", "8.42 left"),
    (0, "USD", "$0.00 left"),
    (1, "USD", "less than $0.01 left"),
    (9_999, "USD", "less than $0.01 left"),
    (9_999, "GBP", "less than 0.01 GBP left"),
    (10_000, "USD", "$0.01 left"),
    (-300_000, "USD", "−$0.30 left"),
    (-1, "USD", "−$0.01 left"),
    (999_990_000, "USD", "$999.99 left"),
    (1_204_500_000, "USD", "$1,204.50 left"),
    (i64::MAX, "USD", "$9,223,372,036,854.77 left"),
    (i64::MIN, "USD", "−$9,223,372,036,854.78 left"),
  ] {
    assert_eq!(&*says.money_left(&money(millionths, currency)), said, "{millionths}");
  }
}

#[test]
fn usage_from_before_says_when_it_was() {
  let (thursday, zone, says) = (screen::now(), screen::zone(), english());
  for (at, said) in [
    ("2026-03-12 14:10", "This is from 14:10."),
    ("2026-03-11 23:59", "This is from yesterday at 23:59."),
    ("2026-03-10 09:00", "This is from 10 March at 09:00."),
    ("2025-12-24 09:00", "This is from 24 December at 09:00."),
  ] {
    for why in ["Claude Code didn’t answer", "Claude Code didn’t answer.\n"] {
      assert_eq!(
        *says.not_answered(why, time(at), thursday, &zone),
        format!("Claude Code didn’t answer. {said}")
      );
    }
  }
}
