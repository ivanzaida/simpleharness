use jiff::civil::{Time, Weekday, time};
use jiff::{ToSpan, ZonedDateTime};
use simpleharness_core::settings::{Account, AgentKind};
use simpleharness_link::agent::{Amount, Credits, ExtraUsage, Money, Quota, UsedLimit};

const SESSION: u64 = 5 * 60;
const WEEK: u64 = 7 * 24 * 60;

pub fn is_told(agent: &AgentKind) -> bool {
  match agent {
    AgentKind::Api { name, .. } => ["DeepSeek", "OpenRouter"].contains(&&**name),
    AgentKind::ClaudeCode { .. } | AgentKind::Codex { .. } => true,
  }
}

/// As in the drawings.
pub fn of(account: &Account) -> Quota {
  let now = ZonedDateTime::now();
  match &account.agent {
    AgentKind::ClaudeCode { .. } if account.name == "Personal" => Quota {
      limits: vec![
        limit(SESSION, None, 100, soon(&now, 0)),
        limit(WEEK, None, 62, next(&now, Weekday::Wednesday, time(1, 0, 0, 0))),
      ],
      ..Quota::default()
    },
    AgentKind::ClaudeCode { .. } => {
      let monday = next(&now, Weekday::Monday, time(9, 0, 0, 0));
      Quota {
        limits: vec![
          limit(SESSION, None, 46, soon(&now, 40)),
          limit(WEEK, None, 71, monday),
          limit(WEEK, Some("Fable"), 12, monday),
        ],
        extra: Some(ExtraUsage {
          currency: "USD".into(),
          spent: cents(320),
          of: Some(cents(2000)),
        }),
        ..Quota::default()
      }
    }
    AgentKind::Codex { .. } => Quota {
      limits: vec![limit(WEEK, None, 61, next(&now, Weekday::Sunday, time(13, 30, 0, 0)))],
      credits: Some(Credits::Left(cents(58_700))),
      ..Quota::default()
    },
    AgentKind::Api { name, .. } if name == "DeepSeek" => dollars(842, Some((642, 200))),
    AgentKind::Api { .. } => dollars(1420, None),
  }
}

fn limit(minutes: u64, model: Option<&str>, percent: u8, resets: Option<u64>) -> UsedLimit {
  UsedLimit {
    minutes: Some(minutes),
    model: model.map(Into::into),
    percent,
    resets,
  }
}

fn dollars(left: i64, paid_in_and_given: Option<(i64, i64)>) -> Quota {
  let money = Money {
    currency: "USD".into(),
    left: cents(left),
    paid_in: paid_in_and_given.map(|(paid_in, _)| cents(paid_in)),
    given: paid_in_and_given.map(|(_, given)| cents(given)),
  };
  Quota {
    money: vec![money],
    ..Quota::default()
  }
}

fn cents(cents: i64) -> Amount {
  Amount(cents * 10_000)
}

/// 16:00 and some minutes, if it is after two.
fn soon(now: &ZonedDateTime, minutes: i64) -> Option<u64> {
  let hour = now.with().minute(0).second(0).subsec_nanosecond(0).build().ok()?;
  since_1970(&hour.checked_add(2.hours().minutes(minutes)).ok()?)
}

fn next(now: &ZonedDateTime, day: Weekday, at: Time) -> Option<u64> {
  let first = now.yesterday().ok()?.nth_weekday(1, day).ok()?;
  let first = first.with().time(at).build().ok()?;
  match first > *now {
    true => since_1970(&first),
    false => since_1970(&first.checked_add(1.week()).ok()?),
  }
}

fn since_1970(time: &ZonedDateTime) -> Option<u64> {
  u64::try_from(time.timestamp().as_millisecond()).ok()
}
