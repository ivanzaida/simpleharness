//! The accounts that have used up what they may, for all windows and also after a new start.
//!
//! Only an agent knows when that happens. So every agent that the runner takes is watched from here: how a turn of a chat
//! or of a helper ends, and what comes out when somebody asks whether the account can be used.

use std::collections::HashMap;
use std::sync::{self, Arc, PoisonError};
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use simpleharness_link::agent::Limit;
use tokio::sync::{Mutex, watch};
use tokio::time::sleep;
use tokio_util::task::AbortOnDropHandle;

use super::remembered;
use crate::agent::{Agent, AgentError, Model, Ran, Standing, Steps, Turn};
use crate::event::since_1970;
use crate::settings::SettingsStore;
use crate::store::{Store, StoreError};
use crate::tasks::now;

/// Under which name they are kept.
const NAME: &str = "limits";
/// The computer can sleep while something waits for a time, and its clock can be set. So nothing waits long.
const LONGEST_WAIT: Duration = Duration::from_secs(30);

/// There is one of it for each runner. Dropping it ends its work.
pub struct Limits {
  list: Arc<List>,
  _keeping: AbortOnDropHandle<()>,
}

impl Limits {
  /// With all that was known when the runner ended.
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
    // Meanwhile a time may be over. Nobody has to wait for the task to hear the right thing.
    list.change(|_| ());
    let keeping = AbortOnDropHandle::new(tokio::spawn(list.clone().keep()));
    Ok(Self {
      list,
      _keeping: keeping,
    })
  }

  /// All of them as they are now, and then each time that they change.
  pub fn follow(&self) -> watch::Receiver<Vec<Limit>> {
    self.list.told.subscribe()
  }

  /// The same agent, only that this hears of the limits of its account.
  pub fn watched(&self, account: &str, agent: Arc<dyn Agent>) -> Arc<dyn Agent> {
    Arc::new(Watched {
      agent,
      account: account.into(),
      list: self.list.clone(),
    })
  }

  /// Takes off all that is known of this account, for from now on it may be that of somebody else: it has another key.
  pub fn renew(&self, account: &str) {
    self.list.renew(account);
  }

  /// Comes back when they are saved as they are now.
  pub async fn save(&self) {
    self.list.save().await;
  }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Noted {
  limit: Limit,
  /// The models that have met it, as [`Ran::model`] calls them, where that is not the name in the limit.
  #[serde(default)]
  ran_as: Vec<String>,
  /// When it was found out.
  #[serde(skip, default = "Instant::now")]
  at: Instant,
}

impl Noted {
  /// Whether a turn that went well could not have done so with this limit. With another model it says nothing about one
  /// that is used up by itself.
  fn is_disproved_by(&self, ran: &Ran) -> bool {
    let Some(name) = &self.limit.model else { return true };
    let is_it = |model: &String| model.eq_ignore_ascii_case(name) || self.ran_as.contains(model);
    ran.model.as_ref().is_some_and(is_it)
  }
}

/// An account can be in it more than once: with one model, with another, and as a whole.
struct List {
  settings: Arc<SettingsStore>,
  store: Arc<Store>,
  noted: watch::Sender<Vec<Noted>>,
  /// The part of it that others see.
  told: watch::Sender<Vec<Limit>>,
  /// As it is in the database. Held while that is written, so that an older state never comes after a newer one.
  saved: Mutex<String>,
  /// Since when an account is the one that it is now, if it was another one before while this runner was there.
  renewed: sync::Mutex<HashMap<String, Instant>>,
}

impl List {
  /// The only way to change it. An account that is gone and a time that is over do not stay in it.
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

  /// Something that began at `begun` has met this limit. The newest word counts, also if it has no time and the one before
  /// had.
  fn reached(&self, limit: Limit, ran_as: Option<String>, begun: Instant) {
    let at = Instant::now();
    self.change(|noted| {
      let renewed = self.renewed.lock().unwrap_or_else(PoisonError::into_inner);
      if renewed.get(&limit.account).is_some_and(|renewed| *renewed > begun) {
        return;
      }
      let is_same = |other: &Noted| other.limit.account == limit.account && other.limit.model == limit.model;
      let before = noted.iter().position(is_same).map(|before| noted.remove(before));
      // One limit can be that of several models, and each of them can show that it is over.
      let mut known = before.map(|before| before.ran_as).unwrap_or_default();
      known.extend(ran_as.filter(|model| !known.contains(model)));
      noted.push(Noted {
        limit,
        ran_as: known,
        at,
      });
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

  /// Takes off what is disproved by something that began at `begun` and went well. What was found out since then is newer.
  fn went_well(&self, account: &str, begun: Instant, disproved: impl Fn(&Noted) -> bool) {
    self.change(|noted| {
      noted.retain(|noted| noted.limit.account != account || noted.at > begun || !disproved(noted));
    });
  }

  /// Takes off what is over by itself, and saves every change.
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

/// An agent of whose limits the list hears. A turn that was stopped says nothing about them, and neither does one that
/// failed in another way.
struct Watched {
  agent: Arc<dyn Agent>,
  account: String,
  list: Arc<List>,
}

impl Watched {
  /// Notes the limit, if it was that which ended what began at `begun`.
  fn failed(&self, error: &AgentError, begun: Instant) {
    let (model, until) = match error {
      AgentError::AtLimit { model, until, .. } => (model.as_ref(), until.as_ref()),
      AgentError::OutOfMoney { .. } => (None, None),
      _ => return,
    };
    let limit = Limit {
      account: self.account.clone(),
      model: model.map(|model| model.name.clone()),
      until: until.and_then(since_1970),
    };
    let ran_as = model.and_then(|model| model.ran_as.clone());
    self.list.reached(limit, ran_as, begun);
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
        Err(error) => self.failed(error, begun),
      }
      done
    })
  }

  fn standing(&self) -> BoxFuture<'_, Result<Standing, AgentError>> {
    Box::pin(async {
      let begun = Instant::now();
      let standing = self.agent.standing().await;
      match &standing {
        // Where a time was named, the balance was not what was missing.
        Ok(_) if self.agent.standing_knows_the_balance() => self.list.went_well(&self.account, begun, |noted| {
          noted.limit.model.is_none() && noted.limit.until.is_none()
        }),
        Ok(_) => {}
        Err(error) => self.failed(error, begun),
      }
      standing
    })
  }

  fn standing_knows_the_balance(&self) -> bool {
    self.agent.standing_knows_the_balance()
  }

  fn models(&self) -> BoxFuture<'_, Result<Vec<Model>, AgentError>> {
    self.agent.models()
  }

  fn sign_in(&self) -> BoxFuture<'_, Result<(), AgentError>> {
    Box::pin(async {
      self.agent.sign_in().await?;
      // Nobody says whether it is the same person as before. If it is, the next turn meets the limit again.
      self.list.renew(&self.account);
      Ok(())
    })
  }

  fn tool_name(&self, tool: &str) -> String {
    self.agent.tool_name(tool)
  }
}
