use std::collections::BTreeMap;

use simpleharness_link::agent::{AccountUsage, Amount, Credits, ExtraUsage, Limit, Money, Quota, UsedLimit};
use simpleharness_link::messages::Ask;

use super::scene::{self, CLAUDE, CODEX, DEEPSEEK, OPENROUTER, PERSONAL, time};
use super::stage::Stage;
use super::world::World;

const FIVE_HOURS: u64 = 5 * 60;
const WEEK: u64 = 7 * 24 * 60;

pub fn five_hours(percent: u8, resets: &str) -> UsedLimit {
  UsedLimit {
    length_in_minutes: Some(FIVE_HOURS),
    model: None,
    percent,
    resets: Some(time(resets)),
  }
}

pub fn week(percent: u8, resets: &str) -> UsedLimit {
  UsedLimit {
    length_in_minutes: Some(WEEK),
    ..five_hours(percent, resets)
  }
}

pub fn week_of(model: &str, percent: u8, resets: &str) -> UsedLimit {
  UsedLimit {
    model: Some(model.to_owned()),
    ..week(percent, resets)
  }
}

pub fn cents(cents: i64) -> Amount {
  Amount(cents * 10_000)
}

pub fn limits(limits: impl IntoIterator<Item = UsedLimit>) -> Quota {
  Quota {
    limits: limits.into_iter().collect(),
    ..Quota::default()
  }
}

pub fn with_extra(quota: Quota) -> Quota {
  Quota {
    extra: extra(320, Some(2000)),
    ..quota
  }
}

pub fn with_credits(quota: Quota) -> Quota {
  Quota {
    credits: Some(Credits::Left(Amount(587_400_000))),
    ..quota
  }
}

pub fn dollars(left: i64) -> Money {
  Money {
    currency: "USD".to_owned(),
    left: cents(left),
    paid_in: None,
    given: None,
  }
}

pub fn money(left: i64) -> Quota {
  Quota {
    money: vec![dollars(left)],
    ..Quota::default()
  }
}

pub fn extra(spent: i64, of: Option<i64>) -> Option<ExtraUsage> {
  Some(ExtraUsage {
    currency: "USD".to_owned(),
    spent: cents(spent),
    of: of.map(cents),
  })
}

pub fn quotas() -> BTreeMap<String, Quota> {
  let work = with_extra(limits([
    five_hours(46, "2026-03-12 16:40"),
    week(71, "2026-03-16 09:00"),
    week_of("Fable", 12, "2026-03-16 09:00"),
  ]));
  let codex = with_credits(limits([week(61, "2026-03-15 13:30")]));
  let deepseek = Money {
    paid_in: Some(cents(642)),
    given: Some(cents(200)),
    ..dollars(842)
  };
  BTreeMap::from(
    [
      (
        PERSONAL,
        limits([five_hours(100, "2026-03-12 16:00"), week(62, "2026-03-18 01:00")]),
      ),
      (CLAUDE, work),
      (CODEX, codex),
      (
        DEEPSEEK,
        Quota {
          money: vec![deepseek],
          ..Quota::default()
        },
      ),
      (OPENROUTER, money(1420)),
    ]
    .map(|(account, quota)| (account.to_owned(), quota)),
  )
}

pub fn world() -> World {
  World {
    quotas: quotas(),
    ..scene::world()
  }
}

pub fn at_limit(account: &str, model: Option<&str>, until: Option<&str>) -> Limit {
  Limit {
    account: account.to_owned(),
    model: model.map(str::to_owned),
    ran_as: Vec::new(),
    until: until.map(time),
  }
}

pub fn asked(stage: &Stage) -> Vec<(String, bool)> {
  stage.asked(|ask| match ask {
    Ask::Usage { account, again } => Some((account.clone(), *again)),
    _ => None,
  })
}

pub fn says(stage: &Stage, account: &str, quota: Quota) {
  stage.change(|world| {
    world.quotas.insert(account.to_owned(), quota);
    world.asks_for_usage(account, true, scene::now());
  });
}

pub fn is_asked(stage: &Stage, account: &str, is_asked: bool) {
  stage.change(|world| world.usage_of(account, |own: &mut AccountUsage| own.is_asked = is_asked));
}

pub fn all_told() -> World {
  let mut world = world();
  for account in world.settings.accounts.clone() {
    world.asks_for_usage(&account.id, true, scene::now() - 2 * 60_000);
  }
  world
}

pub fn all_told_with(account: &str, quota: Quota) -> World {
  let mut world = all_told();
  world.quotas.insert(account.to_owned(), quota);
  world.asks_for_usage(account, true, scene::now());
  world
}

pub fn once(accounts: &[&str]) -> Vec<(String, bool)> {
  accounts.iter().map(|account| ((*account).to_owned(), false)).collect()
}
