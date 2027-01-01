use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use reqwest::Client;
use reqwest::header::{CONTENT_TYPE, HeaderName, LOCATION};
use reqwest::redirect::Policy;
use simpleharness_link::messages::{Messages, News, Refusal};
use simpleharness_link::serve::Window;
use simpleharness_link::sign_in::{Handed, SignInTo, comes_back_to};
use simpleharness_link::told;

use tokio_util::sync::CancellationToken;
use url::{Host, Url};

use super::refusal::refused;
use crate::agent::Browser;
use crate::here::past_proxy;

/// An agent asks its maker before it answers the browser.
const LONGEST_ANSWER: Duration = Duration::from_secs(60);
const LONGEST_PAGE: usize = 512 * 1024;

#[derive(Default)]
pub struct SignIns(Mutex<Places>);

#[derive(Default)]
struct Places {
  open: HashMap<SignInTo, Arc<Open>>,
  /// One can be in it twice, for two can hold the same one closed.
  closed: Vec<SignInTo>,
}

pub struct Closed<'a> {
  places: &'a Mutex<Places>,
  to: SignInTo,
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
  window: Window<Messages>,
  /// Where its page sends the browser.
  back: OnceLock<Url>,
  stop: CancellationToken,
  over: CancellationToken,
}

impl Open {
  async fn end(&self) {
    self.stop.cancel();
    self.over.cancelled().await;
  }
}

pub struct Way {
  open: Arc<Open>,
  to: SignInTo,
}

impl Way {
  /// The window would open anything it is given, a program as well.
  fn show(&self, address: &str) -> io::Result<()> {
    let page = page(address).ok_or_else(|| io::Error::other(told!("browser.no_page_for_sign_in")))?;
    if self.open.over.is_cancelled() {
      return Err(io::Error::other(told!("sign_in.over")));
    }
    if let Some(back) = comes_back_to(&page) {
      let _ = self.open.back.set(back);
    }
    let to = self.to.clone();
    let told = self.open.window.tell(&News::SignInAt { page, to });
    told.map_err(|error| io::Error::other(error.told()))
  }

  pub fn browser(self) -> Browser {
    Browser::new(move |address| self.show(address))
  }
}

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
  /// One that is open already is ended first, for its page may have been closed.
  pub async fn run(
    &self,
    to: SignInTo,
    window: &Window<Messages>,
    sign_in: impl AsyncFnOnce(Way) -> Result<(), Refusal>,
  ) -> Result<(), Refusal> {
    let open = Arc::new(Open {
      window: window.clone(),
      back: OnceLock::new(),
      stop: CancellationToken::new(),
      over: CancellationToken::new(),
    });
    let _over = open.over.clone().drop_guard();
    let before = {
      let mut places = locked(&self.0);
      if places.closed.contains(&to) {
        return Err(refused(told!("sign_in.closed")));
      }
      places.open.insert(to.clone(), open.clone())
    };
    if let Some(before) = before {
      before.end().await;
    }
    let way = Way {
      open: open.clone(),
      to: to.clone(),
    };
    // Whatever wins, `select!` has dropped the sign-in before this goes on, and with it the program that it started.
    let done = tokio::select! {
      biased;
      () = open.stop.cancelled() => Err(refused(told!("sign_in.cancelled"))),
      () = window.gone() => Err(refused(told!("sign_in.window_gone"))),
      done = sign_in(way) => done,
    };
    let all = &mut locked(&self.0).open;
    if all.get(&to).is_some_and(|last| Arc::ptr_eq(last, &open)) {
      all.remove(&to);
    }
    done
  }

  /// Nothing but what waits for a sign-in of this window is asked: any other program here could be at a port as well.
  pub async fn comes_back(&self, window: &Window<Messages>, port: u16, path: &str) -> Result<Handed, Refusal> {
    let back = {
      let places = locked(&self.0);
      let mut own = places.open.values().filter(|open| open.window.is(window));
      own.find_map(|open| open.back.get().filter(|back| back.port() == Some(port)).cloned())
    };
    let handed = match back {
      Some(back) => hands(back, path).await,
      None => None,
    };
    handed.ok_or_else(|| refused(told!("sign_in.not_answered")))
  }

  pub async fn end(&self, to: &SignInTo) {
    let open = locked(&self.0).open.get(to).cloned();
    if let Some(open) = open {
      open.end().await;
    }
  }

  /// Nobody can begin another while this is held: what they got by it would stay behind.
  pub async fn close(&self, to: SignInTo) -> Closed<'_> {
    locked(&self.0).closed.push(to.clone());
    let closed = Closed { places: &self.0, to };
    self.end(&closed.to).await;
    closed
  }
}

async fn hands(mut address: Url, path: &str) -> Option<Handed> {
  let (path, query) = match path.split_once('?') {
    Some((path, query)) => (path, Some(query)),
    None => (path, None),
  };
  address.set_path(path);
  address.set_query(query);
  let client = past_proxy(Client::builder(), &address)
    .redirect(Policy::none())
    .timeout(LONGEST_ANSWER)
    .build()
    .ok()?;
  let mut answer = client.get(address.clone()).send().await.ok()?;
  let said = |name: HeaderName| Some(answer.headers().get(name)?.to_str().ok()?.to_owned());
  let location = said(LOCATION).and_then(|to| address.join(&to).ok());
  let kind = said(CONTENT_TYPE).filter(|kind| kind.starts_with("text/"));
  let mut bytes = Vec::new();
  while kind.is_some()
    && let Ok(Some(more)) = answer.chunk().await
  {
    bytes.extend_from_slice(&more);
    if bytes.len() > LONGEST_PAGE {
      return None;
    }
  }
  Some(Handed {
    status: answer.status().as_u16(),
    location,
    kind,
    text: String::from_utf8_lossy(&bytes).into_owned(),
  })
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
