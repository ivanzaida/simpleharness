use simpleharness_ui::usage::{Allowance, Balance, ExtraUsage, Limit, Money};

const MINUTE: u64 = 60_000;
const HOUR: u64 = 60;
const DAY: u64 = 24 * HOUR;

/// The times are those of the drawings, seen from the moment of their pictures.
#[derive(Clone, Copy)]
pub struct Used {
  pub now: u64,
}

impl Used {
  pub fn in_minutes(self, minutes: u64) -> u64 {
    self.now + minutes * MINUTE
  }

  pub fn on_sunday(self) -> u64 {
    self.in_minutes(3 * DAY - 50)
  }

  pub fn on_wednesday(self) -> u64 {
    self.in_minutes(5 * DAY + 10 * HOUR + 40)
  }

  pub fn hours(self, percent: u64) -> Allowance {
    limit(5 * HOUR, percent, self.in_minutes(2 * HOUR + 20))
  }

  pub fn week(self, percent: u64) -> Allowance {
    limit(7 * DAY, percent, self.in_minutes(3 * DAY + 18 * HOUR + 40))
  }

  pub fn week_of(self, model: &str, percent: u64) -> Allowance {
    of_model(model, self.week(percent))
  }

  pub fn until_tomorrow(self) -> Vec<Allowance> {
    let week = |percent| limit(7 * DAY, percent, self.in_minutes(18 * HOUR + 40));
    vec![self.hours(46), week(71), of_model("Fable", week(100))]
  }

  pub fn plan(self, percent: u64) -> Vec<Allowance> {
    vec![self.hours(46), self.week(percent), self.week_of("Fable", 12)]
  }
}

pub fn limit(minutes: u64, percent: u64, resets_at: u64) -> Allowance {
  Allowance::Limit(Limit {
    minutes: Some(minutes),
    only_for: None,
    percent_used: Some(percent),
    resets_at: Some(resets_at),
  })
}

pub fn of_unknown_length(percent: u64) -> Allowance {
  Allowance::Limit(Limit {
    minutes: None,
    only_for: None,
    percent_used: Some(percent),
    resets_at: None,
  })
}

pub fn of_model(model: &str, allowance: Allowance) -> Allowance {
  match allowance {
    Allowance::Limit(limit) => Allowance::Limit(Limit {
      only_for: Some(model.to_owned()),
      ..limit
    }),
    other => other,
  }
}

pub fn dollars(cents: i64) -> Money {
  Money {
    millionths: cents * 10_000,
    currency_code: "USD".to_owned(),
  }
}

pub fn extra_usage() -> Allowance {
  Allowance::ExtraUsage(ExtraUsage {
    spent: dollars(320),
    of: Some(dollars(2000)),
  })
}

pub fn balance(left: Money) -> Allowance {
  Allowance::Balance(Balance {
    left,
    paid_in: None,
    given: None,
  })
}
