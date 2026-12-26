//! The tests in `tests/all` have this file as well, so it takes from its own crate only what stands beside it.

use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, Messages, News, Refusal, Reply};
use simpleharness_link::pages::{AllowedPage, Does, PageAnswer, PageNow, PersonHas, Said};
use simpleharness_link::question::Who;
use simpleharness_link::runner::{Runner, RunnerError, Way};
use simpleharness_link::serve::{Service, Window, serve_one};
use simpleharness_link::window::{Heard, Link};
use tokio::io::{DuplexStream, duplex, split};
use tokio::time::timeout;
use url::Url;

use super::Pages;

#[derive(Clone)]
struct Near(Arc<Pages>);

pub struct Played {
  link: Link<Messages>,
  heard: Heard<Messages>,
}

#[derive(Debug)]
pub struct Asked {
  pub call: u64,
  pub chat: ChatId,
  pub who: Who,
  pub turn: Option<u64>,
  pub page: Option<AllowedPage>,
  pub does: Does,
}

impl Service for Near {
  type Talk = Messages;

  fn answer<'a>(&'a self, window: &'a Window<Messages>, ask: Ask) -> BoxFuture<'a, Result<Reply, Refusal>> {
    match ask {
      Ask::Follow => self.0.comes(window),
      Ask::LooksAt(chat) => self.0.looks_at(window, chat),
      Ask::PageSays { call, answer } => self.0.says(window, call, answer),
      Ask::PageWaits {
        call,
        for_person,
        until,
      } => self.0.waits(window, call, for_person, until),
      other => panic!("{other:?}"),
    }
    Box::pin(async { Ok(Reply::Done) })
  }

  fn works(&self) -> bool {
    false
  }
}

impl Runner for Near {
  fn name(&self) -> &str {
    "Near"
  }

  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>> {
    let (ours, theirs) = duplex(64 * 1024);
    tokio::spawn(serve_one(way(theirs), Arc::new(self.clone())));
    Box::pin(async { Ok(way(ours)) })
  }
}

fn way(stream: DuplexStream) -> Way {
  let (incoming, outgoing) = split(stream);
  Way {
    incoming: Box::new(incoming),
    outgoing: Box::new(outgoing),
  }
}

pub async fn soon<T>(what: impl Future<Output = T>) -> T {
  timeout(Duration::from_secs(60), what).await.expect("in time")
}

pub fn there(number: u64, address: &str) -> PageNow {
  PageNow {
    number,
    address: Url::parse(address).unwrap(),
    title: "Ferry times".into(),
    let_in: false,
    by_way_of: Vec::new(),
    problems: Vec::new(),
    happened: Vec::new(),
  }
}

impl Played {
  pub async fn opens(pages: &Arc<Pages>) -> Self {
    let (link, heard) = soon(Link::open(&Near(pages.clone()))).await.unwrap();
    let window = Self { link, heard };
    window.tells(Ask::Follow).await;
    window
  }

  pub async fn tells(&self, ask: Ask) {
    assert_eq!(soon(self.link.ask(ask)).await.unwrap(), Ok(Reply::Done));
  }

  pub async fn hears(&mut self) -> News {
    soon(self.heard.next()).await.unwrap()
  }

  pub async fn is_asked(&mut self) -> Asked {
    match self.hears().await {
      News::InPage {
        call,
        chat,
        who,
        turn,
        page,
        does,
      } => Asked {
        call,
        chat,
        who,
        turn,
        page,
        does,
      },
      other => panic!("{other:?}"),
    }
  }

  pub async fn says(&self, call: u64, answer: PageAnswer) {
    self.tells(Ask::PageSays { call, answer }).await;
  }

  pub async fn waits(&self, call: u64, for_person: bool) {
    let until = None;
    self
      .tells(Ask::PageWaits {
        call,
        for_person,
        until,
      })
      .await;
  }

  pub async fn waits_until(&self, call: u64, has: PersonHas) {
    self
      .tells(Ask::PageWaits {
        call,
        for_person: true,
        until: Some(has),
      })
      .await;
  }

  pub async fn opens_page(&mut self, page: PageNow) -> Asked {
    let asked = self.is_asked().await;
    assert!(matches!(asked.does, Does::Show(_)), "{asked:?}");
    self.says(asked.call, Ok(Said::Done(page))).await;
    asked
  }
}
