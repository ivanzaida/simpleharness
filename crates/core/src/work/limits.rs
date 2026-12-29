use simpleharness_link::agent::LoginMethod;
use std::collections::HashMap;
use std::sync::{self, Arc, PoisonError};
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use simpleharness_link::agent::{Limit, Quota};
use tokio::sync::{Mutex, watch};
use tokio::time::sleep;
use tokio_util::task::AbortOnDropHandle;

use super::remembered;
use crate::agent::search::{Found, Query, SearchError};
use crate::agent::{Agent, AgentError, Look, Model, Ran, Source, Standing, Steps, Turn};
use crate::event::since_1970;
use crate::hands::Largest;
use crate::settings::SettingsStore;
use crate::store::{Store, StoreError};
use crate::tasks::now;

const NAME: &str = "limits";
/// The computer can sleep while something waits for a time, and its clock can be set. So nothing waits long.
const LONGEST_WAIT: Duration = Duration::from_secs(30);

pub struct Limits {
  list: Arc<List>,
  _keeping: AbortOnDropHandle<()>,
}

impl Limits {
  pub async fn open(store: Arc<Store>, settings: Arc<SettingsStore>) -> Result<Self, StoreError> {
    let noted: Vec<Noted> = remembered::find(&store, NAME).await?.unwrap_or_default();
    let list = Arc::new(List {
      settings,
      store,
      saved: Mutex::new(written(&noted)),
      noted: watch::Sender::new(noted),
      told: watch::Sender::default(),
      renewed: sync::Mutex::default(),
    });
    // Some may be over by now, and whoever asks before the task has run must not hear of them.
    list.change(|_| ());
    let keeping = AbortOnDropHandle::new(tokio::spawn(list.clone().keep()));
    Ok(Self {
      list,
      _keeping: keeping,
    })
  }

  pub fn follow(&self) -> watch::Receiver<Vec<Limit>> {
    self.list.told.subscribe()
  }

  pub fn met_by(&self, account: &str, model: Option<&str>) -> Option<Limit> {
    self.all_met_by(account, model).into_iter().next()
  }

  pub fn with_known_end(&self, account: &str, model: Option<&str>) -> Option<Limit> {
    let met = self.all_met_by(account, model).into_iter();
    met
      .filter(|limit| limit.until.is_some())
      .max_by_key(|limit| limit.until)
  }

  fn all_met_by(&self, account: &str, model: Option<&str>) -> Vec<Limit> {
    let is_met = |limit: &&Limit| {
      let is_over = limit.until.is_some_and(|until| until <= now());
      let Some(name) = &limit.model else {
        return limit.account == account && !is_over;
      };
      let has_it = |model: &str| {
        limit.ran_as.iter().any(|ran| ran == model) || model.to_lowercase().contains(&name.to_lowercase())
      };
      limit.account == account && !is_over && model.is_some_and(has_it)
    };
    self.list.told.borrow().iter().filter(is_met).cloned().collect()
  }

  pub fn watched(&self, account: &str, agent: Arc<dyn Agent>) -> Arc<dyn Agent> {
    Arc::new(Watched {
      agent,
      made: Instant::now(),
      account: account.into(),
      list: self.list.clone(),
    })
  }

  pub fn renew(&self, account: &str) {
    self.list.renew(account);
  }

  pub async fn save(&self) {
    self.list.save().await;
  }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Noted {
  limit: Limit,
  #[serde(skip, default = "Instant::now")]
  at: Instant,
}

impl Noted {
  fn is_disproved_by(&self, ran: &Ran) -> bool {
    let Some(name) = &self.limit.model else { return true };
    let is_it = |model: &String| model.eq_ignore_ascii_case(name) || self.limit.ran_as.contains(model);
    ran.model.as_ref().is_some_and(is_it)
  }
}

/// An account can be in it more than once: with one model, with another, and as a whole.
struct List {
  settings: Arc<SettingsStore>,
  store: Arc<Store>,
  noted: watch::Sender<Vec<Noted>>,
  told: watch::Sender<Vec<Limit>>,
  /// Held while it is written, so that an older state never comes after a newer one.
  saved: Mutex<String>,
  renewed: sync::Mutex<HashMap<String, Instant>>,
}

impl List {
  fn change(&self, change: impl FnOnce(&mut Vec<Noted>)) {
    let (settings, now) = (self.settings.now(), now());
    self.noted.send_if_modified(|noted| {
      let before = noted.clone();
      change(noted);
      noted.retain(|Noted { limit, .. }| {
        settings.account(&limit.account).is_some() && limit.until.is_none_or(|until| until > now)
      });
      let all: Vec<_> = noted.iter().map(|noted| noted.limit.clone()).collect();
      self.told.send_if_modified(|told| {
        let is_new = *told != all;
        *told = all;
        is_new
      });
      *noted != before
    });
  }

  /// The newest word counts, also if it has no time and the one before had.
  fn reached(&self, mut limit: Limit, made: Instant) {
    let at = Instant::now();
    self.change(|noted| {
      let renewed = self.renewed.lock().unwrap_or_else(PoisonError::into_inner);
      if renewed.get(&limit.account).is_some_and(|renewed| *renewed > made) {
        return;
      }
      let is_same = |other: &Noted| other.limit.account == limit.account && other.limit.model == limit.model;
      if let Some(before) = noted.iter().position(is_same) {
        // One limit can be that of several models, and each of them can show that it is over.
        let mut ran_as = noted.remove(before).limit.ran_as;
        limit.ran_as.retain(|model| !ran_as.contains(model));
        ran_as.append(&mut limit.ran_as);
        limit.ran_as = ran_as;
      }
      noted.push(Noted { limit, at });
    });
  }

  /// What is still under way with the account as it was before says nothing about the new one.
  fn renew(&self, account: &str) {
    self.change(|noted| {
      let mut renewed = self.renewed.lock().unwrap_or_else(PoisonError::into_inner);
      renewed.insert(account.into(), Instant::now());
      noted.retain(|noted| noted.limit.account != account);
    });
  }

  fn went_well(&self, account: &str, begun: Instant, disproved: impl Fn(&Noted) -> bool) {
    self.change(|noted| {
      noted.retain(|noted| noted.limit.account != account || noted.at > begun || !disproved(noted));
    });
  }

  async fn keep(self: Arc<Self>) {
    let (mut noted, mut settings) = (self.noted.subscribe(), self.settings.follow());
    loop {
      self.change(|_| ());
      let times = |noted: &[Noted]| noted.iter().filter_map(|noted| noted.limit.until).min();
      let next = times(&noted.borrow_and_update());
      self.save().await;
      let wait = next.map(|next| Duration::from_millis(next.saturating_sub(now())).min(LONGEST_WAIT));
      tokio::select! {
        Ok(()) = noted.changed() => {}
        Ok(()) = settings.changed() => {}
        () = sleep(wait.unwrap_or_default()), if wait.is_some() => {}
      }
    }
  }

  async fn save(&self) {
    let mut saved = self.saved.lock().await;
    let now = written(&self.noted.borrow());
    if *saved == now {
      return;
    }
    match remembered::keep(&self.store, NAME, now.clone()).await {
      Ok(()) => *saved = now,
      Err(error) => tracing::warn!(%error, "which accounts are at their limit is not saved"),
    }
  }
}

fn written(noted: &[Noted]) -> String {
  serde_json::to_string(noted).expect("there are only texts and numbers in it")
}

struct Watched {
  agent: Arc<dyn Agent>,
  /// One of an API has its key from then on, and can begin with its work some seconds later.
  made: Instant,
  account: String,
  list: Arc<List>,
}

impl Watched {
  fn hears(&self, standing: &Result<Standing, AgentError>, begun: Instant) {
    match standing {
      Ok(_) if self.agent.standing_knows_the_balance() => self.has_money(begun),
      Ok(_) => {}
      Err(error) => self.failed(error),
    }
  }

  fn failed(&self, error: &AgentError) {
    let (model, until) = match error {
      AgentError::AtLimit { model, until, .. } => (model.as_ref(), until.as_ref()),
      AgentError::OutOfMoney { .. } => (None, None),
      _ => return,
    };
    let limit = Limit {
      account: self.account.clone(),
      model: model.map(|model| model.name.clone()),
      ran_as: model.and_then(|model| model.ran_as.clone()).into_iter().collect(),
      until: until.and_then(since_1970),
    };
    self.list.reached(limit, self.made);
  }

  fn has_money(&self, begun: Instant) {
    // Where a time was named, the balance was not what was missing.
    let is_of_money = |noted: &Noted| noted.limit.model.is_none() && noted.limit.until.is_none();
    self.list.went_well(&self.account, begun, is_of_money);
  }
}

impl Agent for Watched {
  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<Ran, AgentError>> {
    Box::pin(async move {
      let begun = Instant::now();
      let done = self.agent.run(turn, steps).await;
      match &done {
        Ok(ran) => self
          .list
          .went_well(&self.account, begun, |noted| noted.is_disproved_by(ran)),
        Err(error) => self.failed(error),
      }
      done
    })
  }

  fn look(&self) -> BoxFuture<'_, Look> {
    Box::pin(async {
      let begun = Instant::now();
      let look = self.agent.look().await;
      self.hears(&look.standing, begun);
      look
    })
  }

  fn standing(&self) -> BoxFuture<'_, Result<Standing, AgentError>> {
    Box::pin(async {
      let begun = Instant::now();
      let standing = self.agent.standing().await;
      self.hears(&standing, begun);
      standing
    })
  }

  fn standing_knows_the_balance(&self) -> bool {
    self.agent.standing_knows_the_balance()
  }

  fn source_of_usage(&self) -> Source {
    self.agent.source_of_usage()
  }

  fn usage(&self) -> BoxFuture<'_, Result<Option<Quota>, AgentError>> {
    Box::pin(async {
      let begun = Instant::now();
      let usage = self.agent.usage().await;
      if let Ok(Some(quota)) = &usage
        && quota.account_can_pay
      {
        self.has_money(begun);
      }
      usage
    })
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
      self.agent.sign_in_with(method).await?;
      // Nobody says whether it is the same person as before. If it is, the next turn meets the limit again.
      self.list.renew(&self.account);
      Ok(())
    })
  }

  fn search<'a>(&'a self, query: &'a Query) -> BoxFuture<'a, Result<Found, SearchError>> {
    Box::pin(async move {
      let begun = Instant::now();
      let found = self.agent.search(query).await;
      match &found {
        Ok(_) => self
          .list
          .went_well(&self.account, begun, |noted| noted.is_disproved_by(&Ran::default())),
        Err(SearchError::Unable(error)) => self.failed(error),
        Err(SearchError::Failed(_)) => {}
      }
      found
    })
  }

  fn tool_name(&self, tool: &str) -> String {
    self.agent.tool_name(tool)
  }
}
