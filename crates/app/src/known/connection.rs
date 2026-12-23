//! Reaching the runner, asking it, and hearing what it says.

use std::sync::{Arc, Mutex, Weak};

use simpleharness_link::messages::{Ask, Messages, News, Refusal, Reply};
use simpleharness_link::runner::{Runner, RunnerError};
use simpleharness_link::turn::FailureKind;
use simpleharness_link::window::{Heard, Link};
use tokio::sync::Notify;
use tokio_util::task::AbortOnDropHandle;
use simpleharness_ui::signals::set;
use simpleharness_ui::words;

use crate::desk;
use crate::known::{Connection, Inner, Known, accounts, chats, lock, remembered};

/// The way to the runner.
#[derive(Default)]
pub struct Line {
  link: Mutex<Option<Link<Messages>>>,
  again: Arc<Notify>,
  carrying: Mutex<Option<AbortOnDropHandle<()>>>,
}

/// Begins to reach the runner, and goes on for as long as there is a window.
pub fn begin(known: &Known, runner: Arc<dyn Runner>) {
  let carrying = known.0.runtime.spawn(carry(Arc::downgrade(&known.0), runner));
  *lock(&known.0.line.carrying) = Some(AbortOnDropHandle::new(carrying));
}

pub fn try_again(known: &Known) {
  known.0.line.again.notify_one();
}

pub async fn ask(known: &Known, ask: Ask) -> Result<Reply, Refusal> {
  let link = lock(&known.0.line.link).clone();
  let Some(link) = link else {
    return Err(refusal("The runner, which does the work, is not there."));
  };
  link
    .ask(ask)
    .await
    .unwrap_or_else(|error| Err(refusal(&sentence(&error))))
}

fn refusal(sentence: &str) -> Refusal {
  Refusal {
    kind: FailureKind::Other,
    sentence: sentence.to_owned(),
  }
}

fn sentence(error: &RunnerError) -> String {
  match error {
    RunnerError::NotStarted { why, .. } => format!("The runner, which does the work, can’t be started: {why}"),
    RunnerError::Lost { .. } => "The runner, which does the work, has stopped.".to_owned(),
    other => format!("{other}."),
  }
}

async fn carry(known: Weak<Inner>, runner: Arc<dyn Runner>) {
  loop {
    let reached = Link::<Messages>::open(&*runner).await;
    let Some(here) = known.upgrade().map(Known) else {
      return;
    };
    match reached {
      Ok((link, heard)) => {
        *lock(&here.0.line.link) = Some(link);
        let follow = {
          let known = here.clone();
          async move {
            let _ = known.ask(Ask::Follow).await;
            remembered::read(&known).await;
          }
        };
        here.spawn(follow);
        drop(here);
        listen(&known, heard).await;
        let Some(here) = known.upgrade().map(Known) else {
          return;
        };
        *lock(&here.0.line.link) = None;
        set(&here.0.connection, Connection::Starting);
        here.0.clock.gather().await;
      }
      Err(error) => {
        let why = words::sentence(&sentence(&error));
        set(&here.0.connection, Connection::Gone { why });
        let again = here.0.line.again.clone();
        // Nothing of the window is held while nobody asks for it: it could never end.
        drop(here);
        again.notified().await;
        let Some(here) = known.upgrade().map(Known) else {
          return;
        };
        set(&here.0.connection, Connection::Starting);
      }
    }
  }
}

async fn listen(known: &Weak<Inner>, mut heard: Heard<Messages>) {
  while let Ok(news) = heard.next().await {
    let Some(known) = known.upgrade().map(Known) else {
      return;
    };
    hear(&known, news);
  }
}

fn hear(known: &Known, news: News) {
  let Known(inner) = known;
  match news {
    News::Settings(settings) => accounts::told(known, settings),
    News::Servers(servers) => set(&inner.servers, servers.into()),
    News::Limits(limits) => set(&inner.limits, limits.into()),
    News::Chats(all) => {
      chats::told_all(known, all);
      set(&inner.connection, Connection::There);
      set(&inner.has_begun, true);
    }
    News::Chat(chat) => chats::told(known, chat),
    News::Gone(chat) => chats::gone(known, chat),
    News::Next { chat, look, next } => chats::next(known, chat, look, next),
    News::Tasks { chat, look, tasks } => chats::tasks(known, chat, look, tasks),
    News::Changes { chat, look, files } => chats::changes(known, chat, look, files),
    News::Lost { chat, look, why } => chats::lost(known, chat, look, why),
    News::Show(url) => desk::show(&*inner.outside, &url),
  }
}
