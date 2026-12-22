//! The accounts that have used up what they may, for all windows and also after a new start.
//!
//! Only an agent knows when that happens. So every agent that the runner takes is watched from here: how a turn of a chat
//! or of a helper ends, and what comes out when somebody asks whether the account can be used.

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use simpleharness_link::agent::Limit;
use tokio::sync::{Mutex, watch};
use tokio::time::sleep;
use tokio_util::task::AbortOnDropHandle;

use super::remembered;
use crate::agent::{Agent, AgentError, Model, Standing, Steps, Turn, UsedUpModel};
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

  /// Comes back when they are saved as they are now.
  pub async fn save(&self) {
    self.list.save().await;
  }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Noted {
  limit: Limit,
  /// What a turn asks for that is with the model of this limit, or nothing if that is the default. The limit itself has a
  /// name for it that a turn may not take.
  asked_for: Option<String>,
  /// When it was found out.
  #[serde(skip, default = "Instant::now")]
  at: Instant,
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

  /// The newest word counts, also if it has no time and the one before had.
  fn reached(&self, limit: Limit, asked_for: Option<String>) {
    let at = Instant::now();
    self.change(|noted| {
      noted.retain(|Noted { limit: other, .. }| other.account != limit.account || other.model != limit.model);
      noted.push(Noted { limit, asked_for, at });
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
  /// Notes the limit, if it was that. `asked_for` is the model of the turn.
  fn failed(&self, error: &AgentError, asked_for: Option<String>) {
    let AgentError::AtLimit { model, until, .. } = error else {
      return;
    };
    let limit = Limit {
      account: self.account.clone(),
      model: model.as_ref().map(|model| model.name.clone()),
      until: until.as_ref().and_then(since_1970),
    };
    let asked_for = match model {
      // Most names differ from what a turn takes in nothing but capitals.
      Some(UsedUpModel {
        name,
        was_asked_for: false,
      }) => Some(name.clone()),
      _ => asked_for,
    };
    self.list.reached(limit, asked_for);
  }
}

fn is_same(one: Option<&str>, other: Option<&str>) -> bool {
  match (one, other) {
    (Some(one), Some(other)) => one.eq_ignore_ascii_case(other),
    (one, other) => one == other,
  }
}

impl Agent for Watched {
  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<(), AgentError>> {
    Box::pin(async move {
      let (begun, model) = (Instant::now(), turn.model.clone());
      let done = self.agent.run(turn, steps).await;
      match &done {
        // With another model it says nothing about one that is used up by itself.
        Ok(()) => self.list.went_well(&self.account, begun, |noted| {
          noted.limit.model.is_none() || is_same(noted.asked_for.as_deref(), model.as_deref())
        }),
        Err(error) => self.failed(error, model),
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
        Err(error) => self.failed(error, None),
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
    self.agent.sign_in()
  }
}
