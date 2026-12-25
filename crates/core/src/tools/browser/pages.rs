use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use tokio::sync::OwnedMutexGuard;
use tokio::time::{Instant, sleep};
use tokio_util::task::AbortOnDropHandle;

use super::guard::FilesWithKeys;
use super::shown::{Mine, Pane};
use crate::browser::{Browser, Tab};

pub const IDLE: Duration = Duration::from_secs(5 * 60);
/// Of one script, without the time in which it waits for the person.
pub const LIMIT: Duration = Duration::from_secs(60);
/// Of all agents of a chat. Helpers that have long ended would else keep theirs for as long as the chat works.
const MOST_OF_A_CHAT: usize = 10;

pub struct Pages {
  pub browser: Arc<Browser>,
  pub pane: Pane,
  pub limit: Duration,
  idle: Duration,
  works: Box<dyn Fn() -> bool + Send + Sync>,
  by_helper: Mutex<ByHelper>,
  last_worked: Mutex<Instant>,
  minding: Mutex<Option<AbortOnDropHandle<()>>>,
}

pub type Hosts = Arc<Mutex<HashSet<String>>>;
type ByHelper = HashMap<Option<u32>, Arc<tokio::sync::Mutex<Kept>>>;

pub struct Kept {
  pub tabs: Vec<Tab>,
  pub shown: Vec<Mine>,
  pub why_gone: Option<&'static str>,
  pub given: FilesWithKeys,
  pub named: Hosts,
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
      self.why_gone = Some(why);
      self.given = FilesWithKeys::default();
    }
  }
}

impl Pages {
  pub fn new(
    browser: Arc<Browser>,
    pane: Pane,
    idle: Duration,
    limit: Duration,
    works: impl Fn() -> bool + Send + Sync + 'static,
  ) -> Arc<Self> {
    Arc::new(Self {
      browser,
      pane,
      limit,
      idle,
      works: Box::new(works),
      by_helper: Mutex::default(),
      last_worked: Mutex::new(Instant::now()),
      minding: Mutex::default(),
    })
  }

  /// The calls of one agent wait for each other here.
  pub async fn of(self: &Arc<Self>, helper: Option<u32>) -> OwnedMutexGuard<Kept> {
    let kept = {
      let mut all = self.by_helper();
      let kept = all.entry(helper).or_insert_with(|| {
        Arc::new(tokio::sync::Mutex::new(Kept {
          tabs: Vec::new(),
          shown: Vec::new(),
          why_gone: None,
          given: FilesWithKeys::default(),
          named: Hosts::default(),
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

  fn by_helper(&self) -> MutexGuard<'_, ByHelper> {
    self.by_helper.lock().unwrap_or_else(PoisonError::into_inner)
  }

  /// The number of a helper that is gone is given again. The main agent stays, and may still remember what it had open.
  pub fn forget(&self, helpers: &[u32]) {
    self.by_helper().retain(|helper, kept| match (helper, kept.try_lock()) {
      (Some(helper), _) => !helpers.contains(helper),
      (None, Ok(mut kept)) => {
        kept.lose("the user has gone back in the conversation");
        kept.shown.clear();
        true
      }
      (None, Err(_)) => false,
    });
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
    let all = self.by_helper();
    // One that is in use cannot be had, and is not to be closed either.
    let mut unused: Vec<_> = all.values().filter_map(|kept| kept.try_lock().ok()).collect();
    unused.sort_by_key(|kept| std::cmp::Reverse(kept.used));
    let mut open = 0;
    for kept in &mut unused {
      open += kept.tabs.len();
      if open > MOST_OF_A_CHAT {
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
