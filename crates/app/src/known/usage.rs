use std::mem;
use std::sync::{Arc, Mutex};

use lurq::core::{Effect, Memo, Signal};
use simpleharness_link::agent::{self, AccountUsage, Amount, Quota, Unsaid, UsedLimit};
use simpleharness_link::messages::{Ask, Refusal, With};
use simpleharness_link::settings::AgentKind;
use simpleharness_link::turn::Failure;
use simpleharness_ui::signals::set;
use simpleharness_ui::usage::{Allowance, Balance, Credits, ExtraUsage, Limit, Money};

use crate::known::accounts::is_refused_elsewhere;
use crate::known::connection::asking;
use crate::known::{AtLimit, Known, SignInTo, lock};

const ALL: u8 = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Room {
  /// `counts` is `None` if only a turn has found it out.
  UsedUp {
    limit: AtLimit,
    counts: Option<Allowance>,
  },
  BeyondThePlan(Allowance),
  Within(Allowance),
}

impl Room {
  pub fn counts(self) -> Option<Allowance> {
    match self {
      Self::UsedUp { counts, .. } => counts,
      Self::BeyondThePlan(counts) | Self::Within(counts) => Some(counts),
    }
  }
}

/// Whoever shows only this renders with it, and not with each new number.
#[derive(Clone, PartialEq)]
pub(super) struct UsedUp {
  account: String,
  limits: Vec<UsedLimit>,
  has_more_beyond_the_plan: bool,
}

pub(super) fn used_up(usage: &Signal<Arc<[AccountUsage]>>) -> Memo<Arc<[UsedUp]>> {
  let usage = usage.clone();
  Memo::new(move || {
    usage.with(|all| {
      let used_up = all.iter().filter_map(|own| {
        let quota = &own.said.as_ref()?.quota;
        let limits: Vec<_> = quota.limits.iter().filter(|limit| is_full(limit)).cloned().collect();
        (!limits.is_empty()).then(|| UsedUp {
          account: own.account.clone(),
          limits,
          has_more_beyond_the_plan: beyond_the_plan(quota).is_some(),
        })
      });
      used_up.collect()
    })
  })
}

/// With another key or after a sign-in it can be the account of somebody else, and what was said of it before is gone.
#[derive(Clone, PartialEq)]
struct SignedIn {
  account: String,
  key: Option<String>,
  agent: AgentKind,
  times: u64,
}

pub(super) fn told(known: &Known, usage: Vec<AccountUsage>) {
  let before = known.0.usage.get_untracked();
  let is_new = |own: &&AccountUsage| {
    !before
      .iter()
      .any(|was| was.account == own.account && was.unsaid == own.unsaid)
  };
  let refused: Vec<_> = usage
    .iter()
    .filter(is_new)
    .filter_map(|own| match &own.unsaid {
      Some(Unsaid::Failed(Failure { kind, told })) => {
        let (kind, told) = (kind.clone(), told.clone());
        Some((own.account.clone(), Refusal { kind, told }))
      }
      Some(Unsaid::Never) | None => None,
    })
    .collect();
  set(&known.0.usage, usage.into());
  for (account, refusal) in refused {
    is_refused_elsewhere(known, &account, &refusal, |_| true);
  }
}

impl Known {
  /// Without the accounts that nobody has asked yet.
  pub fn usage(&self) -> &Signal<Arc<[AccountUsage]>> {
    &self.0.usage
  }

  pub fn usage_of(&self, account: &str) -> Option<AccountUsage> {
    let is_own = |usage: &&AccountUsage| usage.account == account;
    self.0.usage.with(|all| all.iter().find(is_own).cloned())
  }

  /// Without one of its own a message goes with the default model of its account.
  pub fn model_of(&self, with: &With) -> Option<String> {
    with.model.clone().or_else(|| {
      let settings = self.0.settings.get();
      self.default_model(settings.account(&with.account)?)
    })
  }

  /// For a render or an effect: it stops reading at what decides, and a memo follows only what its first run has read.
  pub fn used_up(&self, account: &str, model: Option<&str>) -> Option<AtLimit> {
    let hit = self.limit(account, model);
    let is_own = |own: &&UsedUp| own.account == account;
    let numbers = self.0.used_up.with(|all| all.iter().find(is_own).cloned());
    // A turn that was refused did not go on with extra usage or credits, however much is left of them.
    let numbers = numbers.filter(|own| hit.is_some() || !own.has_more_beyond_the_plan);
    let full = numbers.and_then(|own| self.fullest(&own.limits, account, model).cloned());
    let full = full.map(|limit| AtLimit {
      until: limit.resets,
      model: limit.model,
    });
    hit.into_iter().chain(full).max_by_key(|limit| limit.until)
  }

  /// For a render or an effect, as `used_up` is.
  pub fn room(&self, account: &str, model: Option<&str>) -> Option<Room> {
    let quota = self.usage_of(account).and_then(|own| Some(own.said?.quota));
    let quota = quota.unwrap_or_default();
    let fullest = self.fullest(&quota.limits, account, model);
    let counts = match quota.limits.is_empty() {
      true => without_a_plan(&quota),
      false => fullest.map(|own| Allowance::Limit(limit(own))),
    };
    if let Some(limit) = self.used_up(account, model) {
      return Some(Room::UsedUp { limit, counts });
    }
    let beyond = fullest
      .filter(|limit| is_full(limit))
      .and_then(|_| beyond_the_plan(&quota));
    beyond.map(Room::BeyondThePlan).or(counts.map(Room::Within))
  }

  fn fullest<'l>(&self, limits: &'l [UsedLimit], account: &str, model: Option<&str>) -> Option<&'l UsedLimit> {
    let holds = |limit: &&UsedLimit| match (&limit.model, model) {
      (None, _) => true,
      (Some(_), None) => false,
      (Some(limited_as), Some(model)) => self.is_limited_as(limited_as, account, model),
    };
    // What was used before a limit has reset says nothing any longer.
    let is_over = |limit: &&UsedLimit| {
      limit
        .resets
        .is_some_and(|resets| resets <= self.0.clock.by_the_minute())
    };
    let holding = limits.iter().filter(holds).filter(|limit| !is_over(limit));
    holding.max_by_key(|limit| (limit.percent, limit.resets))
  }

  pub fn accounts_of_the_same_agent(&self, account: &str) -> Vec<String> {
    let settings = self.0.settings.get();
    let agent = settings.account(account).map(|account| account.agent.name());
    let accounts = settings.accounts.iter();
    let own = accounts.filter(|account| Some(account.agent.name()) == agent);
    own.map(|account| account.id.clone()).collect()
  }

  pub fn refresh_usage(&self) {
    for account in &self.0.settings.get_untracked().accounts {
      ask(self, &account.id, true);
    }
  }

  /// Each account is asked when it comes into `shown`, and once more when the window or the runner has been away.
  #[must_use]
  pub fn asks_for_usage(&self, shown: impl Fn() -> Vec<String> + Send + Sync + 'static) -> Effect {
    let known = Arc::downgrade(&self.0);
    let asked: Mutex<Vec<SignedIn>> = Mutex::default();
    Effect::new(move || {
      let Some(known) = known.upgrade().map(Self) else {
        return;
      };
      let can_be_seen = known.is_there() && known.0.places.in_front().get();
      let shown = if can_be_seen { shown() } else { Vec::new() };
      let settings = known.0.settings.get();
      let mut now: Vec<SignedIn> = Vec::new();
      for account in shown.iter().filter_map(|id| settings.account(id)) {
        let to = SignInTo::Account(account.id.clone());
        let own = SignedIn {
          account: account.id.clone(),
          key: account.key.clone(),
          agent: account.agent.clone(),
          times: known.times_signed_in(&to).get(),
        };
        if !now.contains(&own) {
          now.push(own);
        }
      }
      let before = mem::replace(&mut *lock(&asked), now.clone());
      for new in now.iter().filter(|own| !before.contains(own)) {
        ask(&known, &new.account, false);
      }
    })
  }
}

/// What the account says comes to all windows as news.
fn ask(known: &Known, account: &str, again: bool) {
  let account = account.to_owned();
  let asked = asking(known, Ask::Usage { account, again });
  known.spawn(async move { drop(asked.await) });
}

pub fn allowances(quota: &Quota) -> Arc<[Allowance]> {
  let limits = quota.limits.iter().map(|own| Allowance::Limit(limit(own)));
  let extra = quota.extra.iter().map(|own| Allowance::ExtraUsage(extra(own)));
  let money = quota.money.iter().map(|own| Allowance::Balance(balance(own)));
  let credits = quota.credits.iter().map(|own| Allowance::Credits(credits(*own)));
  limits.chain(extra).chain(money).chain(credits).collect()
}

fn is_full(limit: &UsedLimit) -> bool {
  limit.percent == ALL
}

fn without_a_plan(quota: &Quota) -> Option<Allowance> {
  // Of several currencies all but one are mostly empty.
  let is_empty = |own: &&Allowance| match own {
    Allowance::Balance(balance) => (balance.left.is_little(), balance.left.millionths <= 0),
    _ => (false, false),
  };
  allowances(quota).iter().min_by_key(is_empty).cloned()
}

fn beyond_the_plan(quota: &Quota) -> Option<Allowance> {
  let is_left = |extra: &&agent::ExtraUsage| extra.of.is_none_or(|of| of > extra.spent);
  let extra = quota
    .extra
    .as_ref()
    .filter(is_left)
    .map(extra)
    .map(Allowance::ExtraUsage);
  extra.or_else(|| {
    let left = quota.credits.map(credits).filter(|left| *left != Credits::Left(0));
    left.map(Allowance::Credits)
  })
}

fn limit(own: &UsedLimit) -> Limit {
  Limit {
    minutes: own.length_in_minutes,
    only_for: own.model.clone(),
    percent_used: Some(own.percent.into()),
    resets_at: own.resets,
  }
}

fn extra(own: &agent::ExtraUsage) -> ExtraUsage {
  ExtraUsage {
    spent: money(own.spent, &own.currency),
    of: own.of.map(|of| money(of, &own.currency)),
  }
}

fn balance(own: &agent::Money) -> Balance {
  let money = |amount| money(amount, &own.currency);
  Balance {
    left: money(own.left),
    paid_in: own.paid_in.map(money),
    given: own.given.map(money),
  }
}

fn credits(own: agent::Credits) -> Credits {
  match own {
    agent::Credits::Left(Amount(millionths)) => {
      Credits::Left(u64::try_from(millionths / 1_000_000).unwrap_or_default())
    }
    agent::Credits::Unlimited => Credits::Unlimited,
  }
}

fn money(Amount(millionths): Amount, currency: &str) -> Money {
  Money {
    millionths,
    currency_code: currency.to_owned(),
  }
}
