//! The sign-ins that are waiting for a person.

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use simpleharness_link::messages::{Messages, News, Refusal};
use simpleharness_link::serve::Window;
use tokio_util::sync::CancellationToken;
use url::Url;

use super::refusal::refused;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum To {
  /// By its id.
  Account(String),
  /// By its name.
  Server(String),
}

/// There is one at most for each account and each server.
#[derive(Default)]
pub struct SignIns(Mutex<HashMap<To, Arc<Open>>>);

struct Open {
  stop: CancellationToken,
  /// Nothing of it is left.
  over: CancellationToken,
}

impl Open {
  async fn end(&self) {
    self.stop.cancel();
    self.over.cancelled().await;
  }
}

/// The browser of the person, which the window opens for this one sign-in.
#[derive(Clone)]
pub struct Way {
  window: Window<Messages>,
  over: CancellationToken,
}

impl Way {
  /// Has the window show a page. It would open anything it is given, a program as well.
  pub fn show(&self, address: &str) -> io::Result<()> {
    let page = Url::parse(address).ok();
    let page = page.filter(|page| matches!(page.scheme(), "https" | "http") && page.has_host());
    let page = page.ok_or_else(|| io::Error::other("it is no page on the web"))?;
    if self.over.is_cancelled() {
      return Err(io::Error::other("the sign-in is over"));
    }
    self.window.tell(&News::Show(page)).map_err(io::Error::other)
  }
}

impl SignIns {
  /// Lets the person of this window sign in. If somebody does so already, that is ended first: they may have closed the
  /// page, and would otherwise have to wait until nobody waits for it any more.
  ///
  /// It ends with its window, for nobody else has the page.
  pub async fn run(
    &self,
    to: To,
    window: &Window<Messages>,
    sign_in: impl AsyncFnOnce(Way) -> Result<(), Refusal>,
  ) -> Result<(), Refusal> {
    let open = Arc::new(Open {
      stop: CancellationToken::new(),
      over: CancellationToken::new(),
    });
    let _over = open.over.clone().drop_guard();
    let before = self.open().insert(to.clone(), open.clone());
    if let Some(before) = before {
      before.end().await;
    }
    let way = Way {
      window: window.clone(),
      over: open.over.clone(),
    };
    // Whatever wins, `select!` has dropped the sign-in before this goes on, and with it the program that it started.
    let done = tokio::select! {
      biased;
      () = open.stop.cancelled() => Err(refused("The sign-in was cancelled.")),
      () = window.gone() => Err(refused("The window that wanted to sign in is gone.")),
      done = sign_in(way) => done,
    };
    let mut all = self.open();
    if all.get(&to).is_some_and(|last| Arc::ptr_eq(last, &open)) {
      all.remove(&to);
    }
    done
  }

  /// Ends the one to this, and comes back when nothing of it is left.
  pub async fn end(&self, to: &To) {
    let open = self.open().get(to).cloned();
    if let Some(open) = open {
      open.end().await;
    }
  }

  fn open(&self) -> MutexGuard<'_, HashMap<To, Arc<Open>>> {
    self.0.lock().unwrap_or_else(PoisonError::into_inner)
  }
}
