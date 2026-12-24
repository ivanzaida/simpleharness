use std::mem;
use std::sync::{Arc, Mutex};

use lurq::core::{Effect, Signal};
use simpleharness_link::agent::{self, AccountUsage, Amount, Quota, UsedLimit};
use simpleharness_link::messages::{Ask, With};
use simpleharness_link::settings::AgentKind;
use simpleharness_ui::usage::{Allowance, Balance, Credits, ExtraUsage, Limit, Money};

use crate::known::connection::asking;
use crate::known::{AtLimit, Known, SignInTo, lock};

const ALL: u64 = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Room {
  /// `counts` is `None` if only a turn has found it out.
  UsedUp {
    limit: AtLimit,
    counts: Option<Allowance>,
  },
  /// The plan is used up, and the work goes on with this.
  Beyond(Allowance),
  Within(Allowance),
}

impl Room {
  pub fn counts(self) -> Option<Allowance> {
    match self {
      Self::UsedUp { counts, .. } => counts,
      Self::Beyond(counts) | Self::Within(counts) => Some(counts),
    }
  }
}

/// With another key or after a sign-in it can be the account of somebody else, and what was said of it before is gone.
#[derive(Clone, PartialEq)]
struct SignedIn {
  account: String,
  key: Option<String>,
  agent: AgentKind,
  times: u64,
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
  pub fn room(&self, account: &str, model: Option<&str>) -> Option<Room> {
    let hit = self.limit(account, model);
    let quota = self.usage_of(account).and_then(|own| Some(own.said?.quota));
    let quota = quota.unwrap_or_default();
    if quota.limits.is_empty() {
      let counts = without_a_plan(&quota);
      return match hit {
        // Who has run out of money is at a limit without an end, and how much there is says more.
        Some(limit) if limit.until.is_some() || counts.is_none() => Some(Room::UsedUp { limit, counts }),
        _ => counts.map(Room::Within),
      };
    }
    let counts = self.fullest(&quota, account, model).map(limit);
    let used_up = counts.iter().filter(|limit| limit.percent_used == Some(ALL));
    let used_up = used_up.map(|limit| AtLimit {
      until: limit.resets_at,
      model: limit.only_for.clone(),
    });
    let at_limit = hit.into_iter().chain(used_up).max_by_key(|limit| limit.until);
    let counts = counts.clone().map(Allowance::Limit);
    match at_limit {
      Some(limit) => Some(beyond_the_plan(&quota).map_or(Room::UsedUp { limit, counts }, Room::Beyond)),
      None => counts.map(Room::Within),
    }
  }

  fn fullest<'q>(&self, quota: &'q Quota, account: &str, model: Option<&str>) -> Option<&'q UsedLimit> {
    let now = self.0.clock.by_the_minute();
    let holds = |limit: &&UsedLimit| match (&limit.model, model) {
      (None, _) => true,
      (Some(_), None) => false,
      (Some(of), Some(model)) => self.is_called(account, model, of),
    };
    // What was used before a limit has reset says nothing any longer.
    let is_over = |limit: &&UsedLimit| limit.resets.is_some_and(|resets| resets <= now);
    let holding = quota.limits.iter().filter(holds).filter(|limit| !is_over(limit));
    holding.max_by_key(|limit| (limit.percent, limit.resets))
  }

  /// All of the same agent, itself among them.
  pub fn accounts_beside(&self, account: &str) -> Vec<String> {
    let settings = self.0.settings.get();
    let agent = settings.account(account).map(|account| account.agent.name());
    let accounts = settings.accounts.iter();
    let own = accounts.filter(|account| Some(account.agent.name()) == agent);
    own.map(|account| account.id.clone()).collect()
  }

  /// Every one of them, whatever is known.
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
      let own = shown.iter().filter_map(|id| settings.account(id)).map(|account| {
        let to = SignInTo::Account(account.id.clone());
        SignedIn {
          account: account.id.clone(),
          key: account.key.clone(),
          agent: account.agent.clone(),
          times: known.times_signed_in(&to).get(),
        }
      });
      let now: Vec<SignedIn> = own.collect();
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
