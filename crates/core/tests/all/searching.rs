use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use futures_util::future::BoxFuture;
use simpleharness_core::agent::search::{Found, Query, SearchError, Searcher, Searchers};
use simpleharness_core::agent::{Agent, AgentError, Browser, Ran, Source, Standing, Steps, Turn};
use simpleharness_core::settings::{AgentKind, Change, NewAccount, SettingsError, SettingsStore};
use simpleharness_core::store::Store;
use simpleharness_core::work::limits::Limits;
use simpleharness_core::work::room::Agents;
use simpleharness_core::work::searching::Searching;
use simpleharness_core::work::usage::{NOT_TWICE_WITHIN, Usage};
use simpleharness_link::agent::Quota;
use simpleharness_link::settings::deepseek;
use tempfile::TempDir;
use tokio::time::timeout;

use crate::support::keys::MemoryKeys;
use crate::support::searchers::found;

/// By account, what is wrong with it.
#[derive(Clone, Copy)]
enum Wrong {
  SignedOut,
  AtLimit { ends: bool },
}

impl Wrong {
  fn error(self) -> AgentError {
    match self {
      Self::SignedOut => AgentError::SignedOut {
        agent: "Codex",
        command: "codex login",
      },
      Self::AtLimit { ends } => AgentError::AtLimit {
        agent: "Codex".into(),
        model: None,
        until: ends.then(|| SystemTime::now() + Duration::from_secs(3600)),
      },
    }
  }
}

#[derive(Clone, Default)]
struct Cast(Arc<Mutex<Script>>);

#[derive(Default)]
struct Script {
  /// Seen by a look at the account.
  standing: HashMap<String, Wrong>,
  /// Seen only by a search.
  searching: HashMap<String, Wrong>,
  looks: Vec<String>,
}

struct Player {
  account: String,
  cast: Cast,
}

impl Agents for Cast {
  fn agent<'a>(
    &'a self,
    _: &'a SettingsStore,
    account: &'a str,
    _: Browser,
  ) -> BoxFuture<'a, Result<Arc<dyn Agent>, SettingsError>> {
    let player = Player {
      account: account.into(),
      cast: self.clone(),
    };
    Box::pin(async { Ok(Arc::new(player) as Arc<dyn Agent>) })
  }
}

impl Agent for Player {
  fn run(&self, _: Turn, _: Steps) -> BoxFuture<'_, Result<Ran, AgentError>> {
    panic!("nobody was to say anything")
  }

  fn standing(&self) -> BoxFuture<'_, Result<Standing, AgentError>> {
    let mut script = self.cast.0.lock().unwrap();
    script.looks.push(self.account.clone());
    let wrong = script.standing.get(&self.account).copied();
    Box::pin(async move { wrong.map_or_else(|| Ok(Standing::default()), |wrong| Err(wrong.error())) })
  }

  fn source_of_usage(&self) -> Source {
    Source::Server
  }

  fn usage(&self) -> BoxFuture<'_, Result<Option<Quota>, AgentError>> {
    Box::pin(async { Ok(Some(Quota::default())) })
  }

  fn search<'a>(&'a self, _: &'a Query) -> BoxFuture<'a, Result<Found, SearchError>> {
    let wrong = self.cast.0.lock().unwrap().searching.get(&self.account).copied();
    Box::pin(async move { wrong.map_or_else(|| Ok(found(&["https://a.example/"])), |wrong| Err(wrong.error().into())) })
  }
}

struct Office {
  settings: Arc<SettingsStore>,
  limits: Arc<Limits>,
  usage: Arc<Usage>,
  searching: Searching,
  cast: Cast,
  _folder: TempDir,
}

impl Office {
  async fn new() -> Self {
    let folder = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&folder.path().join("a.db")).unwrap());
    let settings = SettingsStore::open(store.clone(), Arc::new(MemoryKeys::default()), folder.path());
    let settings = Arc::new(settings.await.unwrap());
    let limits = Arc::new(Limits::open(store.clone(), settings.clone()).await.unwrap());
    let cast = Cast::default();
    let agents = Arc::new(cast.clone());
    let usage = Usage::open(store, settings.clone(), agents.clone(), NOT_TWICE_WITHIN);
    let usage = Arc::new(usage.await.unwrap());
    Self {
      searching: Searching::new(settings.clone(), agents, limits.clone(), usage.clone()),
      settings,
      limits,
      usage,
      cast,
      _folder: folder,
    }
  }

  async fn add(&self, name: &str, agent: AgentKind) -> String {
    let account = NewAccount {
      name: name.into(),
      agent,
      key: None,
      model: None,
      effort: None,
    };
    let id = self.settings.change(Change::AddAccount(account)).await.unwrap();
    id.unwrap()
  }

  fn order(&self, asks: Option<&str>) -> Vec<String> {
    let searchers = self.searching.in_order(asks).into_iter();
    searchers.map(|searcher| searcher.account).collect()
  }

  fn searcher(&self, account: &str, asks: Option<&str>) -> Searcher {
    let mut searchers = self.searching.in_order(asks).into_iter();
    searchers.find(|searcher| searcher.account == account).unwrap()
  }

  async fn search(&self, account: &str) -> Result<Found, SearchError> {
    let query = Query {
      words: "ferries".into(),
      sites: Vec::new(),
    };
    self.searching.search(&self.searcher(account, None), &query).await
  }

  fn goes_wrong(&self, account: &str, wrong: Wrong) {
    let mut script = self.cast.0.lock().unwrap();
    script.searching.insert(account.into(), wrong);
  }

  fn looks(&self) -> usize {
    self.cast.0.lock().unwrap().looks.len()
  }
}

const CLAUDE: &str = "claude-code";
const CODEX: &str = "codex";

#[tokio::test]
async fn searching_goes_by_the_settings_then_who_asks_then_the_rest() {
  let office = Office::new().await;
  let codex = office.add("Work", AgentKind::Codex { own_folder: true }).await;
  let claude = office.add("Work", AgentKind::ClaudeCode { own_folder: true }).await;
  let api = office.add("Main", deepseek()).await;
  let (codex, claude) = (codex.as_str(), claude.as_str());
  assert_eq!(office.order(None), [CLAUDE, claude, CODEX, codex]);
  assert_eq!(office.order(Some(&api)), [CLAUDE, claude, CODEX, codex]);
  assert_eq!(office.order(Some(codex)), [codex, CLAUDE, claude, CODEX]);
  let asks: Vec<_> = office
    .searching
    .in_order(Some(codex))
    .iter()
    .map(|searcher| searcher.asks)
    .collect();
  assert_eq!(asks, [true, false, false, false]);
  assert_eq!(office.searcher(claude, None).name, "Claude Code, Work");

  let chosen = Change::SearchWith(Some(CODEX.into()));
  office.settings.change(chosen).await.unwrap();
  assert_eq!(office.order(Some(claude)), [CODEX, claude, CLAUDE, codex]);
  office
    .settings
    .change(Change::RemoveAccount(CODEX.into()))
    .await
    .unwrap();
  assert_eq!(office.order(Some(claude)), [claude, CLAUDE, codex]);
}

#[tokio::test]
async fn searching_passes_over_who_is_at_a_limit() {
  let office = Office::new().await;
  office.goes_wrong(CLAUDE, Wrong::AtLimit { ends: true });
  office.search(CLAUDE).await.unwrap_err();
  let ready = office.searching.is_ready(&office.searcher(CLAUDE, None)).await;
  assert!(matches!(ready, Err(AgentError::AtLimit { .. })), "{ready:?}");
  assert_eq!(office.looks(), 0);
  let asks = office.searcher(CLAUDE, Some(CLAUDE));
  assert!(office.searching.is_ready(&asks).await.is_ok(), "it is at work");

  // Nobody knows when this one is over, so it is still asked if nobody else can.
  office.goes_wrong(CLAUDE, Wrong::AtLimit { ends: false });
  office.search(CLAUDE).await.unwrap_err();
  assert_eq!(office.order(None), [CODEX, CLAUDE]);
  assert!(office.searching.is_ready(&office.searcher(CLAUDE, None)).await.is_ok());
  office.cast.0.lock().unwrap().searching.clear();
  office.search(CLAUDE).await.unwrap();
  assert_eq!(office.order(None), [CLAUDE, CODEX]);
  assert!(office.limits.follow().borrow().is_empty());
}

#[tokio::test]
async fn searching_looks_at_a_sign_in_once_until_it_turns_out_to_be_gone() {
  let office = Office::new().await;
  let ready = async || office.searching.is_ready(&office.searcher(CODEX, None)).await;
  office
    .cast
    .0
    .lock()
    .unwrap()
    .standing
    .insert(CODEX.into(), Wrong::SignedOut);
  for looks in 1..=2 {
    assert!(matches!(ready().await, Err(AgentError::SignedOut { .. })));
    assert_eq!(office.looks(), looks);
  }
  office.cast.0.lock().unwrap().standing.clear();
  for _ in 0..2 {
    assert!(ready().await.is_ok());
    assert_eq!(office.looks(), 3);
  }
  office.goes_wrong(CODEX, Wrong::SignedOut);
  office.search(CODEX).await.unwrap_err();
  assert!(ready().await.is_ok());
  assert_eq!(office.looks(), 4);
}

#[tokio::test]
async fn searching_has_the_window_told_what_is_used_afterwards() {
  let office = Office::new().await;
  let mut usage = office.usage.follow();
  office.search(CLAUDE).await.unwrap();
  let is_told = usage.wait_for(|all| all.iter().any(|usage| usage.account == CLAUDE && usage.said.is_some()));
  timeout(Duration::from_secs(30), is_told)
    .await
    .expect("it is asked")
    .unwrap();
}
