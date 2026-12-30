//! Takes the place of [`Work`](super::Work) while the data move: nothing holds them open, and the windows still see how far it is.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use simpleharness_link::messages::{Ask, Messages, News, Refusal, Reply, Shown};
use simpleharness_link::serve::{Service, Window};
use simpleharness_link::settings::Settings;
use simpleharness_link::storage::{Stands, Storage};
use simpleharness_link::told;
use tokio::sync::watch;
use tokio::task::spawn_blocking;
use tokio::time::Instant;

use super::refusal::refused;
use super::storing::Ready;
use crate::storage::{Step, Stopped, moves};

/// They were cut off, and come back by themselves.
const COME_BACK_WITHIN: Duration = Duration::from_secs(20);
const WINDOWS_HAVE: Duration = Duration::from_secs(60);
const SAYS_AGAIN: Duration = Duration::from_millis(100);

/// The settings and the chats are what the windows go on to show.
pub struct ToMove {
  pub ready: Ready,
  pub settings: Settings,
  pub chats: Vec<Shown>,
}

pub struct Mover {
  settings: Settings,
  chats: Vec<Shown>,
  now: watch::Sender<Storage>,
  is_cancelled: Arc<AtomicBool>,
  begun: Instant,
  /// Whether somebody will see the app open again.
  is_seen: bool,
  windows: Mutex<Vec<Window<Messages>>>,
  over: Mutex<Option<Over>>,
}

#[derive(Clone, Copy)]
struct Over {
  since: Instant,
  opens: bool,
}

impl Mover {
  pub fn begins(what: ToMove) -> Arc<Self> {
    let ToMove { ready, settings, chats } = what;
    let moving = Stands::Moving {
      done: 0,
      total: ready.size,
    };
    let mover = Arc::new(Self {
      settings,
      chats,
      now: watch::Sender::new(Storage {
        folder: ready.from.display().to_string(),
        size: Some(ready.size),
        stands: moving,
      }),
      is_cancelled: ready.is_cancelled.clone(),
      begun: Instant::now(),
      is_seen: ready.is_seen,
      windows: Mutex::default(),
      over: Mutex::default(),
    });
    let own = mover.clone();
    tokio::spawn(async move {
      let moving = own.clone();
      let moved = spawn_blocking(move || {
        // Kept until the end, so that nothing begins meanwhile.
        let ready = ready;
        moves(&ready.home, &ready.from, &ready.to, &|step| moving.hears(step))
      });
      match moved.await {
        Ok(Ok(())) => tracing::info!("the data are moved"),
        Ok(Err(Stopped::Cancelled)) => tracing::info!("the data are not moved, for somebody has cancelled it"),
        Ok(Err(Stopped::Failed(why))) => tracing::warn!(error = %why, "the data are not moved"),
        Err(error) => tracing::error!(%error, "a fault has broken off the move"),
      }
      own.is_over();
    });
    mover
  }

  fn hears(&self, step: Step) -> bool {
    self.now.send_if_modified(|now| {
      let Stands::Moving { done, total } = &mut now.stands else {
        return false;
      };
      match step {
        Step::Listed { total: all } => *total = all,
        Step::Copied { done: copied } => *done = copied.min(*total),
        _ => return false,
      }
      true
    });
    !self.is_cancelled.load(Ordering::Relaxed)
  }

  fn is_over(&self) {
    let is_there = |window: &Window<Messages>| window.gone().now_or_never().is_none();
    let windows = locked(&self.windows);
    let opens = match windows.is_empty() {
      true => self.is_seen,
      false => windows.iter().any(is_there),
    };
    *locked(&self.over) = Some(Over {
      since: Instant::now(),
      opens,
    });
    self.now.send_modify(|now| now.stands = Stands::Over);
  }

  pub fn opens_the_app(&self) -> bool {
    locked(&self.over).is_some_and(|over| over.opens)
  }

  fn follow(&self, window: &Window<Messages>) -> Result<(), Refusal> {
    let mut now = self.now.subscribe();
    let first = now.borrow_and_update().clone();
    let news = [
      News::Settings(self.settings.clone()),
      News::Storage(first),
      News::Chats(self.chats.clone()),
    ];
    for news in news {
      window.tell(&news).map_err(|error| refused(error.told()))?;
    }
    locked(&self.windows).push(window.clone());
    let window = window.clone();
    tokio::spawn(async move {
      while now.changed().await.is_ok() {
        let news = News::Storage(now.borrow_and_update().clone());
        if window.tell_at_its_pace(&news).await.is_err() {
          return;
        }
        tokio::time::sleep(SAYS_AGAIN).await;
      }
    });
    Ok(())
  }
}

impl Service for Mover {
  type Talk = Messages;

  fn answer<'a>(&'a self, window: &'a Window<Messages>, ask: Ask) -> BoxFuture<'a, Result<Reply, Refusal>> {
    Box::pin(async move {
      match ask {
        Ask::Follow => self.follow(window)?,
        Ask::DoNotMove => self.is_cancelled.store(true, Ordering::Relaxed),
        Ask::LeavesData | Ask::LooksAt(_) | Ask::StopAll | Ask::KeepWorking => {}
        // It has saved all of it before the move, and waits for this before it closes.
        Ask::Remember(_) => {}
        Ask::Remembered => return Ok(Reply::Remembered(None)),
        _ => {
          // The window shows all as it was meanwhile, and a refusal would show in the chat. Later it would keep it from closing.
          let mut now = self.now.subscribe();
          tokio::select! {
            () = window.gone() => {}
            _ = now.wait_for(|now| now.stands == Stands::Over) => {}
          }
          return Err(refused(told!("storage.moves")));
        }
      }
      Ok(Reply::Done)
    })
  }

  fn works(&self) -> bool {
    let over = *locked(&self.over);
    let has_come_back = !self.is_seen || !locked(&self.windows).is_empty();
    over.is_none() || !has_come_back && self.begun.elapsed() < COME_BACK_WITHIN
  }

  fn ends_with_its_windows(&self) -> bool {
    locked(&self.over).is_some()
  }

  fn hands_over(&self) -> bool {
    locked(&self.over).is_some_and(|over| over.since.elapsed() > WINDOWS_HAVE)
  }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
  mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
