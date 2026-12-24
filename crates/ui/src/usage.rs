mod account;
mod line;
mod said;

pub use self::account::{AccountUsage, NotAnswered, Says, heading};

const NEARLY_USED_UP: u64 = 90;

const UNIT: i64 = 1_000_000;
const CENT: i64 = UNIT / 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Allowance {
  Limit(Limit),
  ExtraUsage(ExtraUsage),
  Balance(Balance),
  Credits(Credits),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limit {
  pub minutes: Option<u64>,
  pub only_for: Option<String>,
  pub percent_used: Option<u64>,
  pub resets_at: Option<u64>,
}

/// Both amounts are in the same currency.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtraUsage {
  pub spent: Money,
  pub of: Option<Money>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Balance {
  pub left: Money,
  pub paid_in: Option<Money>,
  pub given: Option<Money>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Credits {
  Left(u64),
  Unlimited,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Money {
  pub millionths: i64,
  pub currency_code: String,
}

impl Allowance {
  /// 100 only if nothing is left: 99.6 is 99.
  pub fn percent_used(&self) -> Option<u64> {
    match self {
      Self::Limit(limit) => limit.percent_used.map(|percent| percent.min(100)),
      Self::ExtraUsage(extra) => extra.percent_used(),
      Self::Balance(_) | Self::Credits(_) => None,
    }
  }

  /// What was used before a limit has reset says nothing any longer.
  pub fn is_short(&self, now: u64) -> bool {
    let is_nearly_used_up = self.percent_used().is_some_and(|percent| percent >= NEARLY_USED_UP);
    match self {
      Self::Limit(limit) => is_nearly_used_up && !limit.has_reset(now),
      Self::ExtraUsage(extra) => is_nearly_used_up || extra.left().is_some_and(|left| left.is_little()),
      Self::Balance(balance) => balance.left.is_little(),
      Self::Credits(_) => false,
    }
  }
}

impl Limit {
  fn has_reset(&self, now: u64) -> bool {
    self.resets_at.is_some_and(|at| at <= now)
  }
}

impl ExtraUsage {
  fn left(&self) -> Option<Money> {
    self.of.as_ref().map(|of| Money {
      millionths: of.millionths.saturating_sub(self.spent.millionths),
      currency_code: of.currency_code.clone(),
    })
  }

  fn percent_used(&self) -> Option<u64> {
    let whole = i128::from(self.of.as_ref()?.millionths);
    let spent = i128::from(self.spent.millionths);
    let percent = if spent >= whole {
      100
    } else {
      spent.max(0) * 100 / whole
    };
    u64::try_from(percent).ok()
  }
}

impl Money {
  pub fn is_little(&self) -> bool {
    let little = if self.is_in("CNY") { 7 * UNIT } else { UNIT };
    self.millionths < little
  }

  fn is_in(&self, code: &str) -> bool {
    self.currency_code.trim().eq_ignore_ascii_case(code)
  }
}

#[cfg(test)]
mod tests {
  use super::{Allowance, Balance, CENT, Credits, ExtraUsage, Limit, Money};

  fn money(cents: i64, currency: &str) -> Money {
    Money {
      millionths: cents * CENT,
      currency_code: currency.into(),
    }
  }

  fn balance(cents: i64, currency: &str) -> Allowance {
    Allowance::Balance(Balance {
      left: money(cents, currency),
      paid_in: None,
      given: None,
    })
  }

  fn extra(spent: i64, of: Option<i64>) -> Allowance {
    Allowance::ExtraUsage(ExtraUsage {
      spent: money(spent, "USD"),
      of: of.map(|of| money(of, "USD")),
    })
  }

  #[test]
  fn usage_of_a_limit_is_short_from_90_percent_until_it_resets() {
    let limit = |percent_used, resets_at| {
      Allowance::Limit(Limit {
        minutes: Some(300),
        only_for: None,
        percent_used,
        resets_at,
      })
    };
    for (used, resets, is_short) in [
      (Some(0), None, false),
      (Some(89), Some(20), false),
      (Some(90), Some(20), true),
      (Some(100), None, true),
      (Some(250), None, true),
      (Some(100), Some(10), false),
      (Some(100), Some(9), false),
      (None, Some(20), false),
    ] {
      assert_eq!(limit(used, resets).is_short(10), is_short, "{used:?} until {resets:?}");
    }
    assert_eq!(limit(Some(250), None).percent_used(), Some(100));
  }

  #[test]
  fn usage_of_money_is_short_below_a_unit_and_below_seven_yuan() {
    for (cents, currency, is_short) in [
      (100, "USD", false),
      (99, "USD", true),
      (-30, "USD", true),
      (700, "CNY", false),
      (699, " cny", true),
      (100, "EUR", false),
      (99, "EUR", true),
    ] {
      assert_eq!(balance(cents, currency).is_short(0), is_short, "{cents} {currency}");
    }
    assert!(!Allowance::Credits(Credits::Left(0)).is_short(0));
  }

  #[test]
  fn usage_beyond_a_plan_is_100_percent_only_if_nothing_is_left() {
    for (spent, of, used, is_short) in [
      (320, Some(2000), Some(16), false),
      (0, Some(2000), Some(0), false),
      (1992, Some(2000), Some(99), true),
      (2000, Some(2000), Some(100), true),
      (2050, Some(2000), Some(100), true),
      (-10, Some(2000), Some(0), false),
      (0, Some(0), Some(100), true),
      (420, Some(500), Some(84), true),
      (i64::MAX / CENT, Some(i64::MAX / CENT), Some(100), true),
      (320, None, None, false),
    ] {
      let extra = extra(spent, of);
      assert_eq!(
        (extra.percent_used(), extra.is_short(0)),
        (used, is_short),
        "{spent} of {of:?}"
      );
    }
  }
}
