use std::collections::HashMap;
use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{Method, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use simpleharness_link::messages::{Messages, News, Refusal};
use simpleharness_link::serve::Window;
use simpleharness_link::sign_in::Handed;
use simpleharness_link::told;
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::time::timeout;
use tokio_util::sync::{CancellationToken, DropGuard};

use super::refusal::refused;
use crate::mcp::sign_in::Page;

/// The other computer asks the maker meanwhile.
const LONGEST_ANSWER: Duration = Duration::from_secs(90);
/// Below it are those of the system.
const LOWEST_PORT: u16 = 1024;

/// For a window that signs in on another computer: the browser is here, and comes back to a port of this computer.
#[derive(Default)]
pub struct Receptions(Arc<Mutex<All>>);

#[derive(Default)]
struct All {
  last: u64,
  open: HashMap<u64, Open>,
  visits: HashMap<u64, Visit>,
}

struct Open {
  port: u16,
  _stop: DropGuard,
}

struct Visit {
  window: Window<Messages>,
  answer: oneshot::Sender<Option<Handed>>,
}

#[derive(Clone)]
struct Porter {
  all: Arc<Mutex<All>>,
  window: Window<Messages>,
  reception: u64,
  port: u16,
}

impl Receptions {
  pub async fn open(&self, window: &Window<Messages>, port: u16) -> Result<u64, Refusal> {
    let taken = || refused(told!("sign_in.port_taken", port = port.to_string()));
    if port < LOWEST_PORT || locked(&self.0).open.values().any(|open| open.port == port) {
      return Err(taken());
    }
    let listeners = listens(port).await.map_err(|_| taken())?;
    let stop = CancellationToken::new();
    let reception = {
      let mut all = locked(&self.0);
      all.last += 1;
      let open = Open {
        port,
        _stop: stop.clone().drop_guard(),
      };
      let reception = all.last;
      all.open.insert(reception, open);
      reception
    };
    let porter = Porter {
      all: self.0.clone(),
      window: window.clone(),
      reception,
      port,
    };
    for listener in listeners {
      let router = Router::new().fallback(received).with_state(porter.clone());
      let served = axum::serve(listener, router).with_graceful_shutdown(stop.clone().cancelled_owned());
      tokio::spawn(served.into_future());
    }
    let (all, window) = (self.0.clone(), window.clone());
    tokio::spawn(async move {
      tokio::select! {
        () = window.gone() => drop(locked(&all).open.remove(&reception)),
        () = stop.cancelled() => {}
      }
    });
    Ok(reception)
  }

  /// Who has come already still gets an answer.
  pub fn close(&self, reception: u64) {
    locked(&self.0).open.remove(&reception);
  }

  pub fn answer(&self, window: &Window<Messages>, visit: u64, page: Option<Handed>) {
    let mut all = locked(&self.0);
    if all.visits.get(&visit).is_some_and(|visit| visit.window.is(window))
      && let Some(visit) = all.visits.remove(&visit)
    {
      let _ = visit.answer.send(page);
    }
  }
}

/// A browser can take `localhost` for either of the two, and another program must not get what is meant for us.
async fn listens(port: u16) -> io::Result<Vec<TcpListener>> {
  let mut all = vec![TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?];
  match TcpListener::bind(SocketAddr::from((Ipv6Addr::LOCALHOST, port))).await {
    Ok(listener) => all.push(listener),
    Err(error) if error.kind() == io::ErrorKind::AddrInUse => return Err(error),
    Err(_) => {}
  }
  Ok(all)
}

async fn received(State(porter): State<Porter>, request: Request) -> Response {
  let host = request.headers().get(header::HOST).and_then(|host| host.to_str().ok());
  let own = ["localhost", "127.0.0.1", "[::1]"].map(|name| format!("{name}:{}", porter.port));
  // A page of somebody else can have its own name lead to this computer.
  if !host.is_some_and(|host| own.iter().any(|own| own.eq_ignore_ascii_case(host))) {
    return StatusCode::BAD_REQUEST.into_response();
  }
  if request.method() != Method::GET {
    return StatusCode::METHOD_NOT_ALLOWED.into_response();
  }
  // Nothing else of the request: a browser sends along the cookies of all that runs on this computer.
  let path = request.uri().path_and_query().map(|path| path.to_string());
  match porter.asks(path.unwrap_or_default()).await {
    Some(page) => shown(page),
    None => Html(Page::NotSignedIn.drawn().1).into_response(),
  }
}

impl Porter {
  async fn asks(&self, path: String) -> Option<Handed> {
    let (answer, answered) = oneshot::channel();
    let visit = {
      let mut all = locked(&self.all);
      all.last += 1;
      let visit = all.last;
      let window = self.window.clone();
      all.visits.insert(visit, Visit { window, answer });
      visit
    };
    let _forgets = Forgets(&self.all, visit);
    let news = News::BrowserCameBack {
      reception: self.reception,
      visit,
      path,
    };
    self.window.tell(&news).ok()?;
    tokio::select! {
      answered = timeout(LONGEST_ANSWER, answered) => answered.ok()?.ok()?,
      () = self.window.gone() => None,
    }
  }
}

struct Forgets<'a>(&'a Mutex<All>, u64);

impl Drop for Forgets<'_> {
  fn drop(&mut self) {
    locked(self.0).visits.remove(&self.1);
  }
}

fn shown(page: Handed) -> Response {
  let location = page.location.filter(|to| matches!(to.scheme(), "https" | "http"));
  let mut response = Response::builder()
    .status(page.status)
    .header(header::CACHE_CONTROL, "no-store")
    .header(header::REFERRER_POLICY, "no-referrer");
  if let Some(kind) = page.kind {
    response = response.header(header::CONTENT_TYPE, kind);
  }
  if let Some(location) = location {
    response = response.header(header::LOCATION, location.as_str());
  }
  let response = response.body(Body::from(page.text));
  response.unwrap_or_else(|_| StatusCode::BAD_GATEWAY.into_response())
}

fn locked(all: &Mutex<All>) -> MutexGuard<'_, All> {
  all.lock().unwrap_or_else(PoisonError::into_inner)
}
