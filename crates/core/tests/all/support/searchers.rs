use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use simpleharness_core::agent::AgentError;
use simpleharness_core::agent::search::{Found, Hit, Query, SearchError, Searcher, Searchers};

type Answer = Result<Found, SearchError>;
type Plays = dyn Fn(String, Query) -> BoxFuture<'static, Answer> + Send + Sync;
type IsReady = dyn Fn(&str) -> Option<AgentError> + Send + Sync;

/// They are asked in the order of their names here, whoever asks.
pub struct Stage {
  names: Vec<&'static str>,
  is_ready: Box<IsReady>,
  plays: Box<Plays>,
  did: Mutex<Vec<String>>,
}

impl Stage {
  pub fn new<F>(names: &[&'static str], plays: impl Fn(String, Query) -> F + Send + Sync + 'static) -> Self
  where
    F: Future<Output = Answer> + Send + 'static,
  {
    Self {
      names: names.into(),
      is_ready: Box::new(|_| None),
      plays: Box::new(move |name, query| Box::pin(plays(name, query))),
      did: Mutex::default(),
    }
  }

  pub fn that_finds(address: &'static str) -> Arc<Self> {
    Arc::new(Self::new(&["Claude Code, Work"], async move |_, _| {
      Ok(found(&[address]))
    }))
  }

  pub fn not_ready(self, why: impl Fn(&str) -> Option<AgentError> + Send + Sync + 'static) -> Self {
    Self {
      is_ready: Box::new(why),
      ..self
    }
  }

  /// `name: query` for each search, in the order in which they began.
  pub fn did(&self) -> Vec<String> {
    self.did.lock().unwrap().clone()
  }
}

impl Searchers for Stage {
  fn in_order(&self, asks: Option<&str>) -> Vec<Searcher> {
    let searchers = self.names.iter().map(|name| Searcher {
      account: name.to_string(),
      name: name.to_string(),
      asks: asks == Some(name),
    });
    searchers.collect()
  }

  fn is_ready<'a>(&'a self, searcher: &'a Searcher) -> BoxFuture<'a, Result<(), AgentError>> {
    Box::pin(async { (self.is_ready)(&searcher.name).map_or(Ok(()), Err) })
  }

  fn search<'a>(&'a self, searcher: &'a Searcher, query: &'a Query) -> BoxFuture<'a, Answer> {
    self
      .did
      .lock()
      .unwrap()
      .push(format!("{}: {}", searcher.name, query.words));
    (self.plays)(searcher.name.clone(), query.clone())
  }
}

pub fn found(addresses: &[&str]) -> Found {
  let hits = addresses.iter().map(|address| Hit {
    title: "A page".into(),
    address: address.to_string(),
    piece: "What it says.".into(),
  });
  Found {
    hits: hits.collect(),
    said: String::new(),
  }
}
