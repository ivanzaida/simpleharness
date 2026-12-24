use std::sync::Arc;

use jiff::tz::TimeZone;

use super::{Allowance, CENT, Credits, ExtraUsage, Money};
use crate::i18n::Words;
use crate::under_message::{Past, Since};
use crate::words::{MONTHS, Until, in_one_line, local, whole};

const HOUR: u64 = 60;
const DAY: u64 = 24 * HOUR;
const WEEK: u64 = 7 * DAY;
const SHORTEST_MONTH: u64 = 28 * DAY;
const LONGEST_MONTH: u64 = 31 * DAY;

const RESETS: Until = Until {
  today: "usage.resets.today",
  tomorrow: "usage.resets.tomorrow",
  from_monday: [
    "usage.resets.monday",
    "usage.resets.tuesday",
    "usage.resets.wednesday",
    "usage.resets.thursday",
    "usage.resets.friday",
    "usage.resets.saturday",
    "usage.resets.sunday",
  ],
  later: "usage.resets.later",
};

const UPDATED: Past = Past {
  now: "usage.updated.now",
  minutes: "usage.updated.minutes",
  hours: "usage.updated.hours",
  days: "usage.updated.days",
  of_this_year: "usage.updated.of_this_year",
  of_another_year: "usage.updated.of_another_year",
};

const SHORT_DAYS: [&str; 7] = [
  "usage.resets_short.monday",
  "usage.resets_short.tuesday",
  "usage.resets_short.wednesday",
  "usage.resets_short.thursday",
  "usage.resets_short.friday",
  "usage.resets_short.saturday",
  "usage.resets_short.sunday",
];

const SHORT_MONTHS: [&str; 12] = [
  "usage.short_months.january",
  "usage.short_months.february",
  "usage.short_months.march",
  "usage.short_months.april",
  "usage.short_months.may",
  "usage.short_months.june",
  "usage.short_months.july",
  "usage.short_months.august",
  "usage.short_months.september",
  "usage.short_months.october",
  "usage.short_months.november",
  "usage.short_months.december",
];

impl Words {
  pub fn allowance(&self, allowance: &Allowance) -> Arc<str> {
    let limit = match allowance {
      Allowance::Limit(limit) => limit,
      Allowance::ExtraUsage(_) => return self.t("usage.extra"),
      Allowance::Balance(_) => return self.t("usage.balance"),
      Allowance::Credits(_) => return self.t("usage.credits"),
    };
    let long = match limit.minutes {
      None | Some(0) => self.t("usage.limit.of_unknown_length"),
      Some(DAY) => self.t("usage.limit.day"),
      Some(WEEK) => self.t("usage.limit.week"),
      Some(SHORTEST_MONTH..=LONGEST_MONTH) => self.t("usage.limit.month"),
      Some(minutes) if minutes.is_multiple_of(DAY) => self.t_count("usage.limit.days", whole(minutes / DAY)),
      Some(minutes) if minutes.is_multiple_of(HOUR) => self.t_count("usage.limit.hours", whole(minutes / HOUR)),
      Some(minutes) => self.t_count("usage.limit.minutes", whole(minutes)),
    };
    match &limit.only_for {
      Some(model) => self.t_args(
        "usage.limit.of_model",
        [("limit", &*long), ("model", &in_one_line(model))],
      ),
      None => long,
    }
  }

  pub fn used_or_left(&self, allowance: &Allowance) -> Arc<str> {
    match allowance {
      Allowance::Limit(_) => self.percent_used(allowance.percent_used()),
      Allowance::ExtraUsage(extra) => match extra.left() {
        Some(left) => self.money_left(&left),
        None => self.left_of(extra),
      },
      Allowance::Balance(balance) => self.money_left(&balance.left),
      Allowance::Credits(Credits::Left(many)) => self.t_args("usage.left", [("amount", self.number(whole(*many)))]),
      Allowance::Credits(Credits::Unlimited) => self.t("usage.unlimited"),
    }
  }

  pub(crate) fn percent_used(&self, percent: Option<u64>) -> Arc<str> {
    match percent {
      Some(percent) => self.t_args("usage.used", [("percent", percent)]),
      None => self.t("usage.not_known"),
    }
  }

  pub(crate) fn left_of(&self, extra: &ExtraUsage) -> Arc<str> {
    match (extra.left(), &extra.of) {
      (Some(left), Some(of)) => {
        let amounts = [("left", self.money(&left)), ("whole", self.money(of))];
        self.t_args("usage.left_of", amounts)
      }
      _ => self.t_args("usage.spent", [("amount", self.money(&extra.spent))]),
    }
  }

  pub fn money_left(&self, money: &Money) -> Arc<str> {
    self.t_args("usage.left", [("amount", self.money(money))])
  }

  /// Rounded down, for there must not be less than it says.
  pub fn money(&self, money: &Money) -> Arc<str> {
    if (1..CENT).contains(&money.millionths) {
      return self.t_args("usage.money.less", [("money", self.cents(1, money))]);
    }
    let cents = money.millionths.div_euclid(CENT);
    let amount = self.cents(cents.unsigned_abs(), money);
    match cents {
      ..0 => self.t_args("usage.money.below_zero", [("money", amount)]),
      _ => amount,
    }
  }

  fn cents(&self, cents: u64, of: &Money) -> Arc<str> {
    let units = self.number(whole(cents / 100));
    let amount = format!("{units}{}{:02}", self.t("words.point"), cents % 100);
    let currency = in_one_line(of.currency_code.trim());
    match () {
      () if of.is_in("USD") => self.t_args("usage.money.dollars", [("amount", amount)]),
      () if of.is_in("CNY") => self.t_args("usage.money.yuan", [("amount", amount)]),
      () if currency.is_empty() => amount.into(),
      () => self.t_args("usage.money.other", [("amount", amount), ("currency", currency)]),
    }
  }

  pub fn resets(&self, at: u64, now: u64, zone: &TimeZone) -> Arc<str> {
    match at <= now {
      true => self.t("usage.resets.since"),
      false => self.over(&RESETS, at, now, zone),
    }
  }

  /// In the card it stands beside the name of a model, and "tomorrow", or a time behind a date, would cut that.
  pub fn resets_short(&self, at: u64, now: u64, zone: &TimeZone) -> Arc<str> {
    if at <= now {
      return self.t("usage.resets.since");
    }
    let (at, now) = (local(at, zone), local(now, zone));
    let time = [("time", at.strftime("%H:%M").to_string())];
    match (at.date() - now.date()).get_days() {
      ..=0 => self.t_args("usage.resets.today", time),
      1..=6 => self.t_args(SHORT_DAYS[at.weekday().to_monday_zero_offset() as usize], time),
      _ => {
        let (day, month) = (at.day().to_string(), self.t(SHORT_MONTHS[at.month() as usize - 1]));
        self.t_args("usage.resets_short.later", [("day", &*day), ("month", &*month)])
      }
    }
  }

  pub fn updated(&self, at: u64, now: u64, zone: &TimeZone) -> Arc<str> {
    self.past(&UPDATED, Since::of(at, now, zone))
  }

  pub fn not_answered(&self, why: &str, said: u64, now: u64, zone: &TimeZone) -> Arc<str> {
    let why = in_one_line(why);
    let why = why.trim_end().trim_end_matches('.');
    let (said, now) = (local(said, zone), local(now, zone));
    let time = said.strftime("%H:%M").to_string();
    match (now.date() - said.date()).get_days() {
      ..=0 => self.t_args("usage.from.today", [("why", why), ("time", &time)]),
      1 => self.t_args("usage.from.yesterday", [("why", why), ("time", &time)]),
      _ => {
        let (day, month) = (said.day().to_string(), self.t(MONTHS[said.month() as usize - 1]));
        let place = [("why", why), ("day", &day), ("month", &month), ("time", &time)];
        self.t_args("usage.from.earlier", place)
      }
    }
  }
}
