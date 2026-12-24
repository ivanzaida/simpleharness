use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use tokio::sync::OwnedMutexGuard;
use tokio::time::{Instant, sleep};
use tokio_util::task::AbortOnDropHandle;

use super::guard::Given;
use crate::browser::{Browser, Tab};

pub const IDLE: Duration = Duration::from_secs(5 * 60);
/// Of all agents of a chat. Helpers that have long ended would else keep theirs for as long as the chat works.
const MOST_OF_A_CHAT: usize = 10;

pub struct Pages {
  pub browser: Arc<Browser>,
  idle: Duration,
  works: Box<dyn Fn() -> bool + Send + Sync>,
  /// The main agent under `None`, and each helper under its number.
  owners: Mutex<HashMap<Option<u32>, Arc<tokio::sync::Mutex<Kept>>>>,
  last_worked: Mutex<Instant>,
  minding: Mutex<Option<AbortOnDropHandle<()>>>,
}

pub struct Kept {
  pub tabs: Vec<Tab>,
  /// Why those of before are gone, until it is told.
  pub gone: Option<&'static str>,
  pub given: Given,
  used: Instant,
  last: u64,
}

impl Kept {
  pub fn next(&mut self) -> u64 {
    self.last += 1;
    self.last
  }

  pub fn lose(&mut self, why: &'static str) {
    if !std::mem::take(&mut self.tabs).is_empty() {
      self.gone = Some(why);
      self.given = Given::default();
    }
  }
}

impl Pages {
  pub fn new(browser: Arc<Browser>, idle: Duration, works: impl Fn() -> bool + Send + Sync + 'static) -> Arc<Self> {
    Arc::new(Self {
      browser,
      idle,
      works: Box::new(works),
      owners: Mutex::default(),
      last_worked: Mutex::new(Instant::now()),
      minding: Mutex::default(),
    })
  }

  /// The calls of one agent wait for each other here.
  pub async fn of(self: &Arc<Self>, owner: Option<u32>) -> OwnedMutexGuard<Kept> {
    let kept = {
      let mut owners = self.owners.lock().unwrap_or_else(PoisonError::into_inner);
      let kept = owners.entry(owner).or_insert_with(|| {
        Arc::new(tokio::sync::Mutex::new(Kept {
          tabs: Vec::new(),
          gone: None,
          given: Given::default(),
          used: Instant::now(),
          last: 0,
        }))
      });
      kept.clone()
    };
    self.mind();
    let mut kept = kept.lock_owned().await;
    kept.used = Instant::now();
    kept
  }

  fn mind(self: &Arc<Self>) {
    let mut minding = self.minding.lock().unwrap_or_else(PoisonError::into_inner);
    minding.get_or_insert_with(|| {
      let (pages, every) = (Arc::downgrade(self), self.idle / 20);
      AbortOnDropHandle::new(tokio::spawn(mind(pages, every)))
    });
  }

  fn tidy(&self) {
    let mut worked = self.last_worked.lock().unwrap_or_else(PoisonError::into_inner);
    if (self.works)() {
      *worked = Instant::now();
    }
    let owners = self.owners.lock().unwrap_or_else(PoisonError::into_inner);
    // One that is in use cannot be had, and is not to be closed either.
    let mut unused: Vec<_> = owners.values().filter_map(|kept| kept.try_lock().ok()).collect();
    unused.sort_by_key(|kept| std::cmp::Reverse(kept.used));
    let mut all = 0;
    for kept in &mut unused {
      all += kept.tabs.len();
      if all > MOST_OF_A_CHAT {
        kept.lose("other agents of this chat have opened many others since");
      } else if kept.used.max(*worked).elapsed() >= self.idle {
        kept.lose("nobody had used it for some minutes");
      }
    }
  }
}

async fn mind(pages: Weak<Pages>, every: Duration) {
  loop {
    sleep(every).await;
    let Some(pages) = pages.upgrade() else { return };
    pages.tidy();
  }
}
