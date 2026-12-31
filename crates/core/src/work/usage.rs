use simpleharness_link::agent::LoginMethod;
use std::collections::HashMap;
use std::mem;
use std::panic::AssertUnwindSafe;
use std::sync::{self, Arc, PoisonError};
use std::time::{Duration, Instant};

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, join_all};
use serde::{Deserialize, Serialize};
use simpleharness_link::agent::{AccountUsage, Amount, Credits, ExtraUsage, Limit, Quota, Said, Unsaid, UsedLimit};
use simpleharness_link::messages::Refusal;
use simpleharness_link::told;
use simpleharness_link::turn::Failure;
use tokio::runtime::Handle;
use tokio::sync::{Mutex, Notify, Semaphore, watch};
use tokio::time::sleep;
use tokio_util::task::AbortOnDropHandle;

use super::limits::Limits;
use super::room::Agents;
use super::{no_browser, remembered};
use crate::agent::search::{Found, Query, SearchError};
use crate::agent::{Agent, AgentError, Look, Model, Ran, Source, Standing, Steps, Turn};
use crate::hands::Largest;
use crate::settings::SettingsStore;
use crate::store::{Store, StoreError};
use crate::tasks::now;

const NAME: &str = "usage";
const PROGRAMS_AT_ONCE: usize = 2;
pub const NOT_TWICE_WITHIN: Duration = Duration::from_secs(20);
const ALL: u8 = 100;
/// In milliseconds. The time of one reset need not be the same to the second each time that it is told.
const ONE_RESET: u64 = 60 * 60 * 1000;

fn lasts(source: Source) -> Duration {
  match source {
    Source::Program => Duration::from_secs(5 * 60),
    Source::Server | Source::Nobody => Duration::from_secs(60),
  }
}

fn is_recent(said: &Said, source: Source, now: u64) -> bool {
  // An answer can come from the future, if the clock was set back.
  let age = now.checked_sub(said.at).map(Duration::from_millis);
  age.is_some_and(|age| age < lasts(source))
}

fn used_up(said: &Said, source: Source, now: u64, is_it: impl Fn(&str) -> bool) -> Option<&UsedLimit> {
  if !is_recent(said, source, now) || pays_beyond_the_plan(&said.quota) {
    return None;
  }
  let holds = |limit: &&UsedLimit| limit.model.as_deref().is_none_or(&is_it);
  let is_ahead = |limit: &&UsedLimit| limit.resets.is_some_and(|resets| resets > now);
  let full = said.quota.limits.iter().filter(|limit| limit.percent == ALL);
  full.filter(holds).filter(is_ahead).max_by_key(|limit| limit.resets)
}

fn pays_beyond_the_plan(quota: &Quota) -> bool {
  let is_left = |extra: &ExtraUsage| extra.of.is_none_or(|of| of > extra.spent);
  let has_credits = match quota.credits {
    Some(Credits::Left(left)) => left > Amount(0),
    Some(Credits::Unlimited) => true,
    None => false,
  };
  has_credits || quota.extra.as_ref().is_some_and(is_left)
}

pub struct Usage {
  list: Arc<List>,
  _keeping: AbortOnDropHandle<()>,
}

impl Usage {
  pub async fn open(
    store: Arc<Store>,
    settings: Arc<SettingsStore>,
    agents: Arc<dyn Agents>,
    limits: Arc<Limits>,
    not_twice_within: Duration,
  ) -> Result<Self, StoreError> {
    let kept: Vec<Kept> = remembered::find(&store, NAME).await?.unwrap_or_default();
    let saved = Mutex::new(written(&kept));
    let places = kept.into_iter().map(|Kept { account, said }| {
      let said = Some(said);
      (
        account,
        Place {
          said,
          ..Place::default()
        },
      )
    });
    let list = Arc::new(List {
      settings,
      store,
      agents,
      limits,
      not_twice_within,
      places: sync::Mutex::new(Places {
        of: places.collect(),
        ..Places::default()
      }),
      told: watch::Sender::default(),
      changed: Notify::new(),
      programs: Semaphore::new(PROGRAMS_AT_ONCE),
      saved,
      runtime: Handle::current(),
    });
    list.change(|_| ());
    let keeping = AbortOnDropHandle::new(tokio::spawn(list.clone().keep()));
    Ok(Self {
      list,
      _keeping: keeping,
    })
  }

  pub fn follow(&self) -> watch::Receiver<Vec<AccountUsage>> {
    self.list.told.subscribe()
  }

  pub fn watched(&self, account: &str, agent: Arc<dyn Agent>) -> Arc<dyn Agent> {
    Arc::new(Watched {
      agent,
      account: account.into(),
      list: self.list.clone(),
    })
  }

  pub fn ask(&self, account: &str, again: bool) {
    self.list.ask(account, if again { Need::New } else { Need::OldWillDo });
  }

  /// Only what the account has said lately, and only with a time at which it is over.
  pub fn at_limit(&self, account: &str, source: Source, is_it: impl Fn(&str) -> bool) -> Option<Limit> {
    let told = self.list.told.borrow();
    let own = told.iter().find(|own| own.account == account)?;
    let limit = used_up(own.said.as_ref()?, source, now(), is_it)?;
    Some(Limit {
      account: account.into(),
      model: limit.model.clone(),
      ran_as: Vec::new(),
      until: limit.resets,
    })
  }

  pub async fn quiet(&self, account: &str) -> Quiet {
    self.list.quiet(account).await
  }

  pub async fn close(&self) {
    join_all(self.list.end_all().into_iter().map(Asking::end)).await;
  }

  pub async fn save(&self) {
    self.list.save().await;
  }
}

impl Drop for Usage {
  fn drop(&mut self) {
    self.list.end_all();
  }
}

/// Until it is dropped, nobody asks for this account. What was asked before has ended, and is asked again afterwards.
pub struct Quiet {
  list: Arc<List>,
  account: String,
}

impl Quiet {
  /// What still runs with the account as it was before says nothing about the new one.
  pub fn renew(&self) {
    self.list.change(|places| {
      if let Some(place) = places.of.get_mut(&self.account) {
        let Place { held, wanted, .. } = mem::take(place);
        *place = Place {
          held,
          wanted,
          renewed: Some(Instant::now()),
          ..Place::default()
        };
      }
    });
  }
}

impl Drop for Quiet {
  fn drop(&mut self) {
    let wanted = self.list.change(|places| {
      let place = places.of.get_mut(&self.account)?;
      place.held -= 1;
      match place.held {
        0 => place.wanted.take(),
        _ => None,
      }
    });
    if let Some(need) = wanted {
      self.list.ask(&self.account, need);
    }
  }
}

#[derive(Serialize, Deserialize)]
struct Kept {
  account: String,
  said: Said,
}

fn written(kept: &[Kept]) -> String {
  serde_json::to_string(kept).expect("there are only texts and numbers in it")
}

/// The later ones ask for more.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Need {
  OldWillDo,
  New,
  /// It waits until the account may be asked again, and comes to nothing if no window is there by then.
  AfterTurn,
}

#[derive(Debug, PartialEq)]
enum Begins {
  Now,
  In(Duration),
  Not,
}

struct Asking {
  number: u64,
  need: Need,
  is_told: bool,
  task: AbortOnDropHandle<()>,
}

impl Asking {
  async fn end(self) {
    self.task.abort();
    let _ = self.task.await;
  }
}

#[derive(Default)]
struct Places {
  of: HashMap<String, Place>,
  last: u64,
  is_closed: bool,
}

impl Places {
  /// `None` if the ask with this number was ended, though it may still run for a moment.
  fn asks(&mut self, account: &str, number: u64) -> Option<&mut Place> {
    let place = self.of.get_mut(account)?;
    let is_it = place.asking.as_ref().is_some_and(|asking| asking.number == number);
    is_it.then_some(place)
  }
}

#[derive(Default)]
struct Place {
  said: Option<Said>,
  unsaid: Option<Unsaid>,
  asking: Option<Asking>,
  asked: Option<Instant>,
  answered: Option<Instant>,
  renewed: Option<Instant>,
  held: usize,
  wanted: Option<Need>,
}

impl Place {
  fn begins(&self, need: Need, source: Source, not_twice_within: Duration, now: u64, instant: Instant) -> Begins {
    if need == Need::OldWillDo && self.is_known(source, now, instant) {
      return Begins::Not;
    }
    let since = self.asked.map(|asked| instant.saturating_duration_since(asked));
    match since.map_or(Duration::ZERO, |since| not_twice_within.saturating_sub(since)) {
      wait if wait.is_zero() => Begins::Now,
      wait if need == Need::AfterTurn || !self.is_answered() => Begins::In(wait),
      _ => Begins::Not,
    }
  }

  /// The last ask can have been ended by a sign-in that came to nothing.
  fn is_answered(&self) -> bool {
    self.answered >= self.asked
  }

  fn is_known(&self, source: Source, now: u64, instant: Instant) -> bool {
    match (&self.unsaid, &self.said) {
      (Some(Unsaid::Never), _) => self
        .answered
        .is_some_and(|answered| instant.saturating_duration_since(answered) < lasts(source)),
      (Some(Unsaid::Failed(_)), _) | (None, None) => false,
      (None, Some(said)) => {
        let has_reset = |limit: &UsedLimit| limit.resets.is_some_and(|resets| resets > said.at && resets <= now);
        is_recent(said, source, now) && !said.quota.limits.iter().any(has_reset)
      }
    }
  }

  fn told(&self, account: &str) -> Option<AccountUsage> {
    let usage = AccountUsage {
      account: account.into(),
      said: self.said.clone(),
      is_asked: self.asking.as_ref().is_some_and(|asking| asking.is_told),
      unsaid: self.unsaid.clone(),
    };
    (usage.said.is_some() || usage.is_asked || usage.unsaid.is_some()).then_some(usage)
  }

  fn renew(&mut self, limit: UsedLimit) {
    let known = self.said.iter_mut().flat_map(|said| &mut said.quota.limits);
    let mut same =
      known.filter(|known| known.length_in_minutes == limit.length_in_minutes && is_one_model(known, &limit));
    if let Some(known) = same.next() {
      // It can be rounded up, and with 100 all models would count as used up. That is for the account to say.
      let limit = UsedLimit {
        percent: limit.percent.min(known.percent.max(ALL - 1)),
        resets: limit.resets.or(known.resets),
        ..limit
      };
      known.percent = percent_now(known, &limit);
      known.resets = limit.resets;
    }
  }

  fn hears(&mut self, mut quota: Quota) {
    let known = self.said.iter().flat_map(|said| &said.quota.limits);
    // After 100 even one percent less counts, for then the models can be used again.
    let known: Vec<_> = known.filter(|known| known.percent < ALL).collect();
    for limit in &mut quota.limits {
      let is_same =
        |known: &&&UsedLimit| (known.length_in_minutes, &known.model) == (limit.length_in_minutes, &limit.model);
      if let Some(known) = known.iter().find(is_same) {
        limit.percent = percent_now(known, limit);
      }
    }
    self.said = Some(Said { at: now(), quota });
  }
}

/// A turn and an ask round in two ways: the same state can be 83 percent for the one and 82 for the other.
fn percent_now(known: &UsedLimit, limit: &UsedLimit) -> u8 {
  let resets = known.resets.zip(limit.resets);
  let is_one_period = resets.is_some_and(|(known, now)| known.abs_diff(now) < ONE_RESET);
  match is_one_period && limit.percent + 1 == known.percent {
    true => known.percent,
    false => limit.percent,
  }
}

/// The same model can be `Opus` in one place and `Claude Opus` in another.
fn is_one_model(known: &UsedLimit, limit: &UsedLimit) -> bool {
  match (&known.model, &limit.model) {
    (Some(known), Some(name)) => known.to_lowercase().contains(&name.to_lowercase()),
    (known, name) => known == name,
  }
}

struct List {
  settings: Arc<SettingsStore>,
  store: Arc<Store>,
  agents: Arc<dyn Agents>,
  limits: Arc<Limits>,
  not_twice_within: Duration,
  places: sync::Mutex<Places>,
  told: watch::Sender<Vec<AccountUsage>>,
  changed: Notify,
  programs: Semaphore,
  /// Held while it is written, so that an older state never comes after a newer one.
  saved: Mutex<String>,
  /// A turn can be dropped where there is none.
  runtime: Handle,
}

impl List {
  fn change<T>(&self, change: impl FnOnce(&mut Places) -> T) -> T {
    let mut places = self.places.lock().unwrap_or_else(PoisonError::into_inner);
    let done = change(&mut places);
    let settings = self.settings.now();
    places.of.retain(|account, _| settings.account(account).is_some());
    let accounts = settings.accounts.iter().map(|account| &account.id);
    let all: Vec<_> = accounts
      .filter_map(|account| places.of.get(account)?.told(account))
      .collect();
    let is_new = self.told.send_if_modified(|told| {
      let is_new = *told != all;
      *told = all;
      is_new
    });
    if is_new {
      self.changed.notify_one();
    }
    done
  }

  fn ask(self: &Arc<Self>, account: &str, need: Need) {
    self.change(|places| {
      if places.is_closed || self.settings.now().account(account).is_none() {
        return;
      }
      places.last += 1;
      let number = places.last;
      let place = places.of.entry(account.into()).or_default();
      if place.held > 0 {
        place.wanted = place.wanted.max(Some(need));
      } else if let Some(asking) = &mut place.asking {
        asking.need = asking.need.max(need);
      } else {
        let look = self.clone().look(account.into(), number);
        place.asking = Some(Asking {
          number,
          need,
          is_told: false,
          task: AbortOnDropHandle::new(self.runtime.spawn(look)),
        });
      }
    });
  }

  async fn look(self: Arc<Self>, account: String, number: u64) {
    let (agent, source) = loop {
      // With the key that the account has now.
      let agent = match self.agents.agent(&self.settings, &account, no_browser()).await {
        Ok(agent) => self.limits.watched(&account, agent),
        Err(error) => {
          let Refusal { kind, told } = error.into();
          return self.note(&account, number, Err(Failure { kind, told }));
        }
      };
      let source = agent.source_of_usage();
      if source == Source::Nobody {
        return self.note(&account, number, Ok(None));
      }
      match self.begins(&account, number, source) {
        Begins::Now => break (agent, source),
        Begins::In(wait) => sleep(wait).await,
        Begins::Not => return,
      }
    };
    let _place = match source {
      Source::Program => self.programs.acquire().await.ok(),
      Source::Server | Source::Nobody => None,
    };
    self.change(|places| {
      if let Some(place) = places.asks(&account, number) {
        place.asked = Some(Instant::now());
      }
    });
    let answer = AssertUnwindSafe(agent.usage()).catch_unwind().await;
    let answer = answer.unwrap_or_else(|_| Err(AgentError::Failed(told!("agent.fault"))));
    self.note(&account, number, answer.map_err(|error| (&error).into()));
  }

  fn begins(&self, account: &str, number: u64, source: Source) -> Begins {
    self.change(|places| {
      let Some(place) = places.asks(account, number) else {
        return Begins::Not;
      };
      let need = place.asking.as_ref().map_or(Need::OldWillDo, |asking| asking.need);
      let begins = match need == Need::AfterTurn && self.told.receiver_count() == 0 {
        true => Begins::Not,
        false => place.begins(need, source, self.not_twice_within, now(), Instant::now()),
      };
      let is_told = begins == Begins::Now || !place.is_answered();
      match &mut place.asking {
        Some(asking) if begins != Begins::Not => asking.is_told = is_told,
        asking => *asking = None,
      }
      begins
    })
  }

  fn note(&self, account: &str, number: u64, answer: Result<Option<Quota>, Failure>) {
    self.change(|places| {
      let Some(place) = places.asks(account, number) else {
        return;
      };
      place.asking = None;
      place.answered = Some(Instant::now());
      place.unsaid = match answer {
        Ok(Some(quota)) => {
          place.hears(quota);
          None
        }
        Ok(None) => {
          place.said = None;
          Some(Unsaid::Never)
        }
        Err(failure) => Some(Unsaid::Failed(failure)),
      };
    });
  }

  async fn quiet(self: &Arc<Self>, account: &str) -> Quiet {
    let asking = self.change(|places| {
      let place = places.of.entry(account.into()).or_default();
      place.held += 1;
      let asking = place.asking.take();
      place.wanted = place.wanted.max(asking.as_ref().map(|asking| asking.need));
      asking
    });
    // Before anything is waited for, so that it is over also if this is dropped.
    let quiet = Quiet {
      list: self.clone(),
      account: account.into(),
    };
    if let Some(asking) = asking {
      asking.end().await;
    }
    quiet
  }

  fn end_all(&self) -> Vec<Asking> {
    self.change(|places| {
      places.is_closed = true;
      let all = places.of.values_mut();
      all.filter_map(|place| place.asking.take()).collect()
    })
  }

  async fn keep(self: Arc<Self>) {
    let mut settings = self.settings.follow();
    loop {
      self.change(|_| ());
      self.save().await;
      tokio::select! {
        () = self.changed.notified() => {}
        Ok(()) = settings.changed() => {}
      }
    }
  }

  async fn save(&self) {
    let mut saved = self.saved.lock().await;
    let kept = |usage: &AccountUsage| {
      let (account, said) = (usage.account.clone(), usage.said.clone()?);
      Some(Kept { account, said })
    };
    let kept: Vec<_> = self.told.borrow().iter().filter_map(kept).collect();
    let now = written(&kept);
    if *saved == now {
      return;
    }
    match remembered::keep(&self.store, NAME, now.clone()).await {
      Ok(()) => *saved = now,
      Err(error) => tracing::warn!(%error, "how much of the accounts is used is not saved"),
    }
  }
}

struct Watched {
  agent: Arc<dyn Agent>,
  account: String,
  list: Arc<List>,
}

struct AfterTurn<'a>(&'a Watched);

impl Drop for AfterTurn<'_> {
  fn drop(&mut self) {
    let Watched { account, list, .. } = self.0;
    if list.told.receiver_count() > 0 {
      list.ask(account, Need::AfterTurn);
    }
  }
}

impl Agent for Watched {
  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<Ran, AgentError>> {
    Box::pin(async move {
      // A turn that is stopped is dropped.
      let _asks = AfterTurn(self);
      let (list, account, begun) = (self.list.clone(), self.account.clone(), Instant::now());
      let steps = steps.renewing(move |limit| {
        list.change(|places| {
          let place = places.of.get_mut(&account);
          if let Some(place) = place.filter(|place| place.renewed.is_none_or(|renewed| renewed < begun)) {
            place.renew(limit);
          }
        });
      });
      self.agent.run(turn, steps).await
    })
  }

  fn search<'a>(&'a self, query: &'a Query) -> BoxFuture<'a, Result<Found, SearchError>> {
    Box::pin(async move {
      let _asks = AfterTurn(self);
      self.agent.search(query).await
    })
  }

  fn look(&self) -> BoxFuture<'_, Look> {
    self.agent.look()
  }

  fn standing(&self) -> BoxFuture<'_, Result<Standing, AgentError>> {
    self.agent.standing()
  }

  fn standing_knows_the_balance(&self) -> bool {
    self.agent.standing_knows_the_balance()
  }

  fn source_of_usage(&self) -> Source {
    self.agent.source_of_usage()
  }

  fn usage(&self) -> BoxFuture<'_, Result<Option<Quota>, AgentError>> {
    self.agent.usage()
  }

  fn sight(&self, model: Option<&str>) -> Option<Largest> {
    self.agent.sight(model)
  }

  fn takes_messages(&self) -> bool {
    self.agent.takes_messages()
  }

  fn keeps_what_was_cut_off(&self) -> bool {
    self.agent.keeps_what_was_cut_off()
  }

  fn models(&self) -> BoxFuture<'_, Result<Vec<Model>, AgentError>> {
    self.agent.models()
  }

  fn sign_in(&self) -> BoxFuture<'_, Result<(), AgentError>> {
    self.sign_in_with(None)
  }

  fn sign_in_with(&self, method: Option<LoginMethod>) -> BoxFuture<'_, Result<(), AgentError>> {
    Box::pin(async move {
      // A program that asks can write a renewed token of the old account over the new sign-in.
      let quiet = self.list.quiet(&self.account).await;
      self.agent.sign_in_with(method).await?;
      quiet.renew();
      Ok(())
    })
  }

  fn tool_name(&self, tool: &str) -> String {
    self.agent.tool_name(tool)
  }
}

#[cfg(test)]
mod tests {
  use simpleharness_link::told::Told;
  use simpleharness_link::turn::FailureKind;

  use super::*;

  const SAID_AT: u64 = 1_798_100_000_000;
  const SECOND: u64 = 1000;
  const MINUTE: u64 = 60 * SECOND;

  fn limit(minutes: u64, model: Option<&str>, percent: u8, resets: Option<u64>) -> UsedLimit {
    UsedLimit {
      length_in_minutes: Some(minutes),
      model: model.map(Into::into),
      percent,
      resets,
    }
  }

  fn known(limits: Vec<UsedLimit>) -> Place {
    let quota = Quota {
      limits,
      ..Quota::default()
    };
    let said = Some(Said { at: SAID_AT, quota });
    Place {
      said,
      ..Place::default()
    }
  }

  fn begins(place: &Place, need: Need, source: Source, now: u64, instant: Instant) -> Begins {
    place.begins(need, source, NOT_TWICE_WITHIN, now, instant)
  }

  fn failure() -> Unsaid {
    Unsaid::Failed(Failure {
      kind: FailureKind::Other,
      told: Told::said("It did not answer."),
    })
  }

  #[test]
  fn usage_from_before_will_do_for_a_while() {
    let begins = |place: &Place, source, now| begins(place, Need::OldWillDo, source, now, Instant::now());
    for (source, minutes) in [(Source::Program, 5), (Source::Server, 1)] {
      let place = known(Vec::new());
      let over = SAID_AT + minutes * MINUTE;
      assert_eq!(begins(&place, source, SAID_AT), Begins::Not, "{source:?}");
      assert_eq!(begins(&place, source, over - 1), Begins::Not, "{source:?}");
      assert_eq!(begins(&place, source, over), Begins::Now, "{source:?}");
      assert_eq!(
        begins(&place, source, SAID_AT - 1),
        Begins::Now,
        "the clock was set back"
      );
    }
    assert_eq!(begins(&Place::default(), Source::Program, SAID_AT), Begins::Now);
    let failed = Place {
      unsaid: Some(failure()),
      ..known(Vec::new())
    };
    assert_eq!(begins(&failed, Source::Program, SAID_AT), Begins::Now);
  }

  #[test]
  fn usage_from_before_will_not_do_once_a_limit_has_reset() {
    let resets = |resets| known(vec![limit(300, None, 46, Some(resets)), limit(1, None, 7, None)]);
    let begins = |place: Place, now| begins(&place, Need::OldWillDo, Source::Program, now, Instant::now());
    let soon = SAID_AT + MINUTE;
    assert_eq!(begins(resets(soon), soon - 1), Begins::Not);
    assert_eq!(begins(resets(soon), soon), Begins::Now);
    // Asking again would bring the same.
    assert_eq!(begins(resets(SAID_AT - 1), SAID_AT + 1), Begins::Not);
  }

  #[test]
  fn usage_stops_only_what_is_surely_used_up() {
    let later = SAID_AT + 100 * MINUTE;
    let said = |limits| Said {
      at: SAID_AT,
      quota: Quota {
        limits,
        ..Quota::default()
      },
    };
    let until = |said: &Said, now| {
      let limit = used_up(said, Source::Program, now, |model| model == "Opus");
      limit.and_then(|limit| limit.resets)
    };
    let session = |percent, resets| said(vec![limit(300, None, percent, resets)]);
    let full = session(100, Some(later));
    assert_eq!(until(&full, SAID_AT), Some(later));

    assert_eq!(until(&full, SAID_AT + 5 * MINUTE - 1), Some(later));
    assert_eq!(until(&full, SAID_AT + 5 * MINUTE), None, "it is old");
    assert_eq!(until(&full, SAID_AT - 1), None, "the clock was set back");
    let soon = session(100, Some(SAID_AT + MINUTE));
    assert_eq!(until(&soon, SAID_AT + MINUTE), None, "it has reset");
    assert_eq!(until(&session(100, None), SAID_AT), None);
    assert_eq!(until(&session(99, Some(later)), SAID_AT), None);

    let week = 7 * 24 * 60;
    let of = |model| said(vec![limit(week, Some(model), 100, Some(later))]);
    assert_eq!(until(&of("Opus"), SAID_AT), Some(later));
    assert_eq!(until(&of("Fable"), SAID_AT), None);
    let both = said(vec![
      limit(300, None, 100, Some(later)),
      limit(week, None, 100, Some(later + 1)),
    ]);
    assert_eq!(until(&both, SAID_AT), Some(later + 1), "both have to be over");
  }

  #[test]
  fn usage_stops_nobody_while_something_else_pays() {
    let extra = |spent, of: Option<i64>| {
      Some(ExtraUsage {
        currency: "USD".into(),
        spent: Amount(spent),
        of: of.map(Amount),
      })
    };
    let left = |left| Some(Credits::Left(Amount(left)));
    for (extra, credits, is_stopped) in [
      (None, None, true),
      (extra(5, Some(20)), None, false),
      (extra(5, None), None, false),
      (extra(20, Some(20)), None, true),
      (extra(20, Some(20)), left(1), false),
      (None, left(0), true),
      (None, Some(Credits::Unlimited), false),
    ] {
      let quota = Quota {
        limits: vec![limit(300, None, 100, Some(SAID_AT + MINUTE))],
        extra,
        credits,
        ..Quota::default()
      };
      let said = Said { at: SAID_AT, quota };
      let limit = used_up(&said, Source::Program, SAID_AT, |_| false);
      assert_eq!(limit.is_some(), is_stopped, "{:?}", said.quota);
    }
  }

  #[test]
  fn usage_is_not_asked_for_twice_within_a_moment() {
    let asked = Instant::now();
    let seconds = |seconds| asked + Duration::from_secs(seconds);
    let later = SAID_AT + 10 * MINUTE;
    for unsaid in [None, Some(failure()), Some(Unsaid::Never)] {
      let place = Place {
        asked: Some(asked),
        answered: Some(asked),
        unsaid,
        ..known(Vec::new())
      };
      let begins = |need, instant| begins(&place, need, Source::Program, later, instant);
      for need in [Need::OldWillDo, Need::New] {
        assert_eq!(begins(need, seconds(19)), Begins::Not, "{need:?}");
      }
      assert_eq!(begins(Need::New, seconds(20)), Begins::Now);
      assert_eq!(begins(Need::AfterTurn, seconds(15)), Begins::In(Duration::from_secs(5)));
      assert_eq!(begins(Need::AfterTurn, seconds(20)), Begins::Now);
    }
    let mut never = Place {
      asked: Some(asked),
      answered: Some(asked),
      unsaid: Some(Unsaid::Never),
      ..Place::default()
    };
    let begins = |place: &Place, after| begins(place, Need::OldWillDo, Source::Program, SAID_AT, seconds(after));
    assert_eq!((begins(&never, 299), begins(&never, 300)), (Begins::Not, Begins::Now));
    never.asked = Some(seconds(300));
    assert_eq!(begins(&never, 301), Begins::In(Duration::from_secs(19)));
  }

  #[test]
  fn usage_that_was_never_answered_is_asked_for_again_as_soon_as_it_may_be() {
    let asked = Instant::now();
    let after = |seconds| asked + Duration::from_secs(seconds);
    let unknown = Place {
      asked: Some(asked),
      ..Place::default()
    };
    let old = Place {
      asked: Some(asked),
      answered: asked.checked_sub(Duration::from_secs(60)),
      ..known(Vec::new())
    };
    for (place, now) in [(unknown, SAID_AT), (old, SAID_AT + 10 * MINUTE)] {
      for need in [Need::OldWillDo, Need::New, Need::AfterTurn] {
        let begins = |instant| begins(&place, need, Source::Program, now, instant);
        assert_eq!(begins(after(8)), Begins::In(Duration::from_secs(12)), "{need:?}");
        assert_eq!(begins(after(20)), Begins::Now, "{need:?}");
      }
    }
  }

  #[test]
  fn usage_renews_only_the_limit_that_a_turn_names() {
    let week = 7 * 24 * 60;
    let mut place = known(vec![
      limit(300, None, 46, Some(1)),
      limit(week, None, 71, Some(2)),
      limit(week, Some("Claude Opus"), 12, None),
    ]);
    place.renew(limit(week, Some("opus"), 13, Some(3)));
    place.renew(limit(300, None, 50, None));
    place.renew(limit(week, Some("Sonnet"), 99, None));
    place.renew(limit(60, None, 99, None));
    let expected = [
      limit(300, None, 50, Some(1)),
      limit(week, None, 71, Some(2)),
      limit(week, Some("Claude Opus"), 13, Some(3)),
    ];
    let said = place.said.unwrap();
    assert_eq!((said.quota.limits, said.at), (expected.to_vec(), SAID_AT));

    let mut unknown = Place::default();
    unknown.renew(limit(300, None, 50, None));
    assert_eq!(unknown.said, None, "one limit is not all of them");
  }

  #[test]
  fn usage_does_not_go_back_because_it_is_rounded_in_another_way() {
    let week = |percent, resets| limit(7 * 24 * 60, None, percent, resets);
    let monday = SAID_AT + 1000 * MINUTE;
    let next_monday = Some(monday + 7 * 24 * 60 * MINUTE);
    let asked = |percent, resets| Quota {
      limits: vec![week(percent, resets)],
      ..Quota::default()
    };
    for by_a_turn in [false, true] {
      for (before, now, resets, shown) in [
        (83, 82, Some(monday), 83),
        (83, 82, Some(monday - SECOND), 83),
        (83, 83, Some(monday), 83),
        (83, 84, Some(monday), 84),
        (83, 81, Some(monday), 81),
        (83, 82, next_monday, 82),
        (1, 0, next_monday, 0),
      ] {
        let mut place = known(vec![week(before, Some(monday))]);
        match by_a_turn {
          true => place.renew(week(now, resets)),
          false => place.hears(asked(now, resets)),
        }
        let said = &place.said.unwrap().quota.limits[0];
        assert_eq!((said.percent, said.resets), (shown, resets), "{before}, then {now}");
      }
    }

    let mut unused = known(vec![week(1, Some(monday))]);
    unused.hears(asked(0, None));
    assert_eq!(unused.said.unwrap().quota.limits, [week(0, None)]);
  }

  #[test]
  fn usage_is_all_only_if_the_account_says_so() {
    let session = |percent| limit(300, None, percent, Some(SAID_AT + MINUTE));
    let mut place = known(vec![session(99)]);
    let percent = |place: &Place| place.said.as_ref().unwrap().quota.limits[0].percent;
    let asked = |percent| Quota {
      limits: vec![session(percent)],
      ..Quota::default()
    };
    place.renew(session(100));
    assert_eq!(percent(&place), 99);
    place.hears(asked(100));
    for share in [100, 99] {
      place.renew(session(share));
      assert_eq!(percent(&place), 100);
    }
    place.hears(asked(99));
    assert_eq!(percent(&place), 99);
  }
}
