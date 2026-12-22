//! The sign-ins that are waiting for a person.

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use simpleharness_link::messages::{Messages, News, Refusal};
use simpleharness_link::serve::Window;

use tokio_util::sync::CancellationToken;
use url::{Host, Url};

use super::refusal::refused;
use crate::agent::Browser;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum To {
  /// By its id.
  Account(String),
  /// By its name.
  Server(String),
}

/// There is one at most for each account and each server.
#[derive(Default)]
pub struct SignIns(Mutex<Places>);

#[derive(Default)]
struct Places {
  open: HashMap<To, Arc<Open>>,
  /// Where nobody can sign in now. Two can hold the same one closed.
  closed: Vec<To>,
}

/// Nobody can sign in there for as long as this is held.
pub struct Closed<'a> {
  places: &'a Mutex<Places>,
  to: To,
}

impl Drop for Closed<'_> {
  fn drop(&mut self) {
    let closed = &mut locked(self.places).closed;
    if let Some(at) = closed.iter().position(|to| *to == self.to) {
      closed.swap_remove(at);
    }
  }
}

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
pub struct Way {
  window: Window<Messages>,
  over: CancellationToken,
}

impl Way {
  /// Has the window show a page. It would open anything it is given, a program as well.
  fn show(&self, address: &str) -> io::Result<()> {
    let page = page(address).ok_or_else(|| io::Error::other("the address for it is no page on the web"))?;
    if self.over.is_cancelled() {
      return Err(io::Error::other("the sign-in is over"));
    }
    self.window.tell(&News::Show(page)).map_err(io::Error::other)
  }

  /// As the agents and the servers take it.
  pub fn browser(self) -> Browser {
    Browser::new(move |address| self.show(address))
  }
}

/// `None` if it is anything but a page on the web, or on this computer for a server that runs here.
fn page(address: &str) -> Option<Url> {
  let page = Url::parse(address).ok()?;
  let here = match page.host()? {
    Host::Domain(name) => name == "localhost",
    Host::Ipv4(address) => address.is_loopback(),
    Host::Ipv6(address) => address.is_loopback(),
  };
  (page.scheme() == "https" || page.scheme() == "http" && here).then_some(page)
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
    let before = {
      let mut places = locked(&self.0);
      if places.closed.contains(&to) {
        return Err(refused(
          "This is just being changed or removed. Try again when that is done.",
        ));
      }
      places.open.insert(to.clone(), open.clone())
    };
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
    let all = &mut locked(&self.0).open;
    if all.get(&to).is_some_and(|last| Arc::ptr_eq(last, &open)) {
      all.remove(&to);
    }
    done
  }

  /// Ends the one to this, and comes back when nothing of it is left.
  pub async fn end(&self, to: &To) {
    let open = locked(&self.0).open.get(to).cloned();
    if let Some(open) = open {
      open.end().await;
    }
  }

  /// Ends the one to this, and lets nobody begin another: what they got by it would stay behind when this is gone.
  pub async fn close(&self, to: To) -> Closed<'_> {
    locked(&self.0).closed.push(to.clone());
    let closed = Closed { places: &self.0, to };
    self.end(&closed.to).await;
    closed
  }
}

fn locked(places: &Mutex<Places>) -> MutexGuard<'_, Places> {
  places.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn runner_opens_only_pages() {
    for address in [
      "https://sign-in.example/a?b=c",
      "http://127.0.0.1:4000/authorize",
      "http://localhost/",
      "http://[::1]:80/",
    ] {
      assert!(page(address).is_some(), "{address}");
    }
    for address in [
      "http://sign-in.example/",
      "http://localhost.example/",
      "https:",
      "https://",
      "file:///C:/Windows/System32/calc.exe",
      "file://localhost/C:/Windows/System32/calc.exe",
      r"C:\Windows\System32\calc.exe",
      r"\\server\share\calc.exe",
      "calc.exe",
      "ms-settings:privacy",
      "javascript:alert(1)",
      "",
    ] {
      assert_eq!(page(address), None, "{address}");
    }
  }
}
