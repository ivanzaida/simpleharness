use std::sync::{Arc, Mutex};

use futures_util::future::{BoxFuture, ready};
use simpleharness_core::agent::AgentError;
use simpleharness_core::agent::search::{Found, Hit, Query, SearchError, Searcher, Searchers};

type Answer = Result<Found, SearchError>;
type Plays = dyn Fn(String, Query) -> BoxFuture<'static, Answer> + Send + Sync;
type IsReady = Result<(), AgentError>;
type Looks = dyn Fn(String) -> BoxFuture<'static, IsReady> + Send + Sync;

pub struct Stage {
  names: Vec<&'static str>,
  looks: Box<Looks>,
  plays: Box<Plays>,
  looked_at: Mutex<Vec<String>>,
  did: Mutex<Vec<String>>,
}

impl Stage {
  pub fn new<F>(names: &[&'static str], plays: impl Fn(String, Query) -> F + Send + Sync + 'static) -> Self
  where
    F: Future<Output = Answer> + Send + 'static,
  {
    Self {
      names: names.into(),
      looks: Box::new(|_| Box::pin(ready(Ok(())))),
      plays: Box::new(move |name, query| Box::pin(plays(name, query))),
      looked_at: Mutex::default(),
      did: Mutex::default(),
    }
  }

  pub fn that_finds(address: &'static str) -> Arc<Self> {
    Arc::new(Self::new(&["Claude Code, Work"], async move |_, _| {
      Ok(found(&[address]))
    }))
  }

  pub fn not_ready(self, why: impl Fn(&str) -> Option<AgentError> + Send + Sync + 'static) -> Self {
    self.when_looked_at(move |name| ready(why(&name).map_or(Ok(()), Err)))
  }

  pub fn when_looked_at<F>(self, looks: impl Fn(String) -> F + Send + Sync + 'static) -> Self
  where
    F: Future<Output = IsReady> + Send + 'static,
  {
    Self {
      looks: Box::new(move |name| Box::pin(looks(name))),
      ..self
    }
  }

  pub fn looked_at(&self) -> Vec<String> {
    self.looked_at.lock().unwrap().clone()
  }

  pub fn did(&self) -> Vec<String> {
    self.did.lock().unwrap().clone()
  }
}

impl Searchers for Stage {
  fn best_first(&self, asks: Option<&str>) -> Vec<Searcher> {
    let searchers = self.names.iter().map(|name| Searcher {
      account: name.to_string(),
      name: name.to_string(),
      asks: asks == Some(name),
    });
    searchers.collect()
  }

  fn is_ready<'a>(&'a self, searcher: &'a Searcher) -> BoxFuture<'a, IsReady> {
    self.looked_at.lock().unwrap().push(searcher.name.clone());
    (self.looks)(searcher.name.clone())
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
