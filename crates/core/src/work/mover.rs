//! Takes the place of [`Work`](super::Work) while the data move: nothing holds them open, and the app, which opens again
//! meanwhile, still sees how far it is.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use serde_json::Value;
use simpleharness_link::messages::{Ask, Messages, News, Refusal, Reply, Shown};
use simpleharness_link::serve::{Service, Window};
use simpleharness_link::settings::Settings;
use simpleharness_link::storage::{Stands, Storage};
use simpleharness_link::told;
use tokio::sync::watch;
use tokio::task::spawn_blocking;
use tokio::time::{Instant, sleep};

use super::refusal::refused;
use super::storing::{Ready, worked_in};
use crate::storage::{Step, Stopped, moves, stays};

/// The app is opened again as soon as this begins.
const COME_BACK_WITHIN: Duration = Duration::from_secs(30);
const WINDOWS_HAVE: Duration = Duration::from_secs(60);
const SAYS_AGAIN: Duration = Duration::from_millis(100);
const LOOKS_AGAIN: Duration = Duration::from_millis(50);

pub struct ToMove {
  pub ready: Ready,
  pub settings: Settings,
  pub chats: Vec<Shown>,
  pub remembered: Option<Value>,
}

pub struct Mover {
  settings: Settings,
  chats: Vec<Shown>,
  now: watch::Sender<Storage>,
  is_cancelled: Arc<AtomicBool>,
  begun: Instant,
  remembered: Option<Value>,
  windows: Mutex<Vec<Seat>>,
  over: Mutex<Option<Over>>,
}

struct Seat {
  window: Window<Messages>,
  opens_no_browser: bool,
}

impl Seat {
  fn is_there(&self) -> bool {
    self.window.gone().now_or_never().is_none()
  }
}

#[derive(Clone, Copy)]
struct Over {
  since: Instant,
  opens: bool,
}

impl Mover {
  pub fn begins(what: ToMove, opens: bool) -> Arc<Self> {
    let ToMove {
      ready,
      settings,
      chats,
      remembered,
    } = what;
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
      remembered,
      windows: Mutex::default(),
      over: Mutex::default(),
    });
    let own = mover.clone();
    // A project or a trusted folder can have been added while the agents were waited for. Nobody can add another before this is over.
    let worked_in = worked_in(&own.settings);
    tokio::spawn(async move {
      let is_shown = own.is_shown(opens).await;
      let moving = own.clone();
      let moved = spawn_blocking(move || {
        // Kept until the end, so that nothing begins meanwhile.
        let ready = ready;
        if !is_shown {
          let why = told!("storage.no_window");
          stays(&ready.home, &ready.from, why.clone());
          return Err(Stopped::Failed(why));
        }
        moves(&ready.home, &ready.from, &ready.to, &worked_in, &|step| {
          moving.hears(step)
        })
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

  /// `false` if no window shows how far it is, and lets the person cancel it.
  async fn is_shown(&self, opens: bool) -> bool {
    let is_shown = || {
      let windows = locked(&self.windows);
      let mut there = windows.iter().filter(|seat| seat.is_there()).peekable();
      there.peek().is_some() && there.all(|seat| seat.opens_no_browser)
    };
    while !is_shown() && !self.is_cancelled.load(Ordering::Relaxed) {
      if !opens || self.begun.elapsed() >= COME_BACK_WITHIN {
        return false;
      }
      sleep(LOOKS_AGAIN).await;
    }
    true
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
    let windows = locked(&self.windows);
    let opens = windows.is_empty() || windows.iter().any(Seat::is_there);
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
    locked(&self.windows).push(Seat {
      window: window.clone(),
      opens_no_browser: false,
    });
    let window = window.clone();
    tokio::spawn(async move {
      while now.changed().await.is_ok() {
        let news = News::Storage(now.borrow_and_update().clone());
        if window.tell_at_its_pace(&news).await.is_err() {
          return;
        }
        sleep(SAYS_AGAIN).await;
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
        Ask::LeavesData => {
          let mut windows = locked(&self.windows);
          let own = windows.iter_mut().find(|seat| seat.window.is(window));
          own.into_iter().for_each(|seat| seat.opens_no_browser = true);
        }
        // Nothing is written into a database before the new runner has found it to be the one that was copied.
        Ask::LooksAt(_)
        | Ask::IsUsed { .. }
        | Ask::FollowOrigins
        | Ask::ShowNotice { .. }
        | Ask::StopAll
        | Ask::KeepWorking
        | Ask::Remember(_)
        | Ask::RememberWith { .. }
        | Ask::ForgetOthers => {}
        Ask::Remembered => return Ok(Reply::Remembered(self.remembered.clone())),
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
    let has_come_back = !locked(&self.windows).is_empty();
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
