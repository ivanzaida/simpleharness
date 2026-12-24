use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, UNIX_EPOCH};

use futures_util::future::BoxFuture;
use simpleharness_link::agent::Limit;
use simpleharness_link::settings::AgentKind;

use super::limits::Limits;
use super::room::Agents;
use super::usage::Usage;
use crate::agent::search::{Found, Query, SearchError, Searcher, Searchers};
use crate::agent::{Agent, AgentError, Browser};
use crate::settings::SettingsStore;

/// To look takes the start of a program.
const STAYS_SIGNED_IN: Duration = Duration::from_secs(5 * 60);

pub struct Searching {
  settings: Arc<SettingsStore>,
  agents: Arc<dyn Agents>,
  limits: Arc<Limits>,
  usage: Arc<Usage>,
  /// By account, when it was.
  signed_in: Mutex<HashMap<String, Instant>>,
}

impl Searching {
  pub fn new(settings: Arc<SettingsStore>, agents: Arc<dyn Agents>, limits: Arc<Limits>, usage: Arc<Usage>) -> Self {
    Self {
      settings,
      agents,
      limits,
      usage,
      signed_in: Mutex::default(),
    }
  }

  async fn agent(&self, account: &str) -> Result<Arc<dyn Agent>, AgentError> {
    let agent = self.agents.agent(&self.settings, account, Browser::nowhere()).await;
    let agent = agent.map_err(|error| AgentError::Failed(error.told()))?;
    Ok(self.limits.watched(account, self.usage.watched(account, agent)))
  }

  fn limit(&self, account: &str) -> Option<Limit> {
    let limits = self.limits.follow();
    let limits = limits.borrow();
    let mut whole = limits.iter().filter(|limit| limit.model.is_none());
    whole.find(|limit| limit.account == account).cloned()
  }

  fn signed_in<T>(&self, look: impl FnOnce(&mut HashMap<String, Instant>) -> T) -> T {
    look(&mut self.signed_in.lock().unwrap_or_else(PoisonError::into_inner))
  }
}

impl Searchers for Searching {
  fn in_order(&self, asks: Option<&str>) -> Vec<Searcher> {
    let settings = self.settings.now();
    let accounts = settings.accounts.iter().filter(|account| account.agent.can_search());
    let mut accounts: Vec<_> = accounts.collect();
    accounts.sort_by_key(|account| {
      let is = |id: Option<&str>| id == Some(&account.id);
      // Nobody says when that ends, so it is tried, but only if there is no other.
      let has_no_end = self.limit(&account.id).is_some_and(|limit| limit.until.is_none());
      (
        has_no_end && !is(asks),
        !is(settings.general.search_with.as_deref()),
        !is(asks),
        !matches!(account.agent, AgentKind::ClaudeCode { .. }),
      )
    });
    let searchers = accounts.into_iter().map(|account| Searcher {
      account: account.id.clone(),
      name: format!("{}, {}", account.agent.name(), account.name),
      asks: asks == Some(&account.id),
    });
    searchers.collect()
  }

  fn is_ready<'a>(&'a self, searcher: &'a Searcher) -> BoxFuture<'a, Result<(), AgentError>> {
    let Searcher { account, name, asks } = searcher;
    Box::pin(async move {
      if *asks {
        return Ok(());
      }
      if let Some(until) = self.limit(account).and_then(|limit| limit.until) {
        return Err(AgentError::AtLimit {
          agent: name.clone(),
          model: None,
          until: UNIX_EPOCH.checked_add(Duration::from_millis(until)),
        });
      }
      let was_there = |at: &Instant| at.elapsed() < STAYS_SIGNED_IN;
      if self.signed_in(|known| known.get(account).is_some_and(was_there)) {
        return Ok(());
      }
      self.agent(account).await?.standing().await?;
      self.signed_in(|known| known.insert(account.clone(), Instant::now()));
      Ok(())
    })
  }

  fn search<'a>(&'a self, searcher: &'a Searcher, query: &'a Query) -> BoxFuture<'a, Result<Found, SearchError>> {
    Box::pin(async move {
      let found = self.agent(&searcher.account).await?.search(query).await;
      if let Err(SearchError::Unable(_)) = &found {
        self.signed_in(|known| known.remove(&searcher.account));
      }
      found
    })
  }
}
