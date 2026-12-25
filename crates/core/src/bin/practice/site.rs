use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener};
use std::thread;

use axum::Router;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use serde_json::Value;
use simpleharness_core::agent::search::{Found, Hit, Query};
use simpleharness_core::browser::Net;
use tokio::runtime::Builder;
use url::Url;

mod servers;
mod sign_in;

pub use servers::{FIGMA, GITHUB};

/// Nobody has these names on the web (RFC 2606), and the browser finds our site under every name.
pub const TIMETABLE: &str = "http://ferries.example/timetable";
pub const TICKETS: &str = "http://ferries.example/tickets";
pub const ABOUT_CSV: &str = "http://formats.example/csv";
const MAP: &str = "http://island.example/map";

#[derive(Clone)]
pub struct Site {
  address: Url,
}

impl Site {
  /// At another port if somebody else has this one by now.
  pub fn open(port: Option<u16>) -> io::Result<Self> {
    let at = |port| TcpListener::bind((Ipv4Addr::LOCALHOST, port));
    let listener = match port.map(at) {
      Some(Ok(listener)) => listener,
      _ => at(0)?,
    };
    listener.set_nonblocking(true)?;
    let address = Url::parse(&format!("http://{}/", listener.local_addr()?)).map_err(io::Error::other)?;
    let router = Router::new()
      .route("/timetable", get(timetable))
      .route("/tickets", get(tickets))
      .route("/csv", get(about_csv))
      .route("/map", get(map))
      .route("/github", any(servers::github))
      .merge(sign_in::routes(&address))
      .fallback(nothing);
    let runtime = Builder::new_current_thread().enable_all().build()?;
    // Beside the runner, whose own runtime begins later and ends sooner.
    thread::Builder::new().name("site".into()).spawn(move || {
      runtime.block_on(async {
        let served = async { axum::serve(tokio::net::TcpListener::from_std(listener)?, router).await };
        if let Err(error) = served.await {
          tracing::error!(%error, "the pages to practise with are gone");
        }
      });
    })?;
    Ok(Self { address })
  }

  pub fn port(&self) -> u16 {
    self.address.port().expect("it was given one")
  }

  pub fn at(&self, path: &str) -> Url {
    let mut address = self.address.clone();
    address.set_path(path);
    address
  }

  pub fn was_at(&self, address: &Url, ports: &[u16]) -> bool {
    let is_old = |port| port != self.port() && ports.contains(&port);
    address.host() == self.address.host() && address.port().is_some_and(is_old)
  }

  pub fn account(&self, id: &str) -> Url {
    self.at(&format!("account/{id}"))
  }
}

pub struct OnlyHere(pub u16);

impl Net for OnlyHere {
  fn asked(&self, _: &str, _: u16, _: bool) {}

  /// An address that is kept for examples (RFC 5737), so that a page counts as one of the web and not of this computer.
  fn find(&self, _: &str) -> Option<Vec<IpAddr>> {
    Some(vec![[203, 0, 113, 5].into()])
  }

  fn reach(&self, _: SocketAddr) -> SocketAddr {
    (Ipv4Addr::LOCALHOST, self.0).into()
  }
}

fn page(title: &str, body: &str) -> Response {
  let html = format!("<!doctype html><meta charset=utf-8><title>{title}</title><main><h1>{title}</h1>{body}</main>");
  ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], html).into_response()
}

fn json(status: StatusCode, value: &Value) -> Response {
  (status, [(header::CONTENT_TYPE, "application/json")], value.to_string()).into_response()
}

async fn nothing() -> Response {
  (
    StatusCode::NOT_FOUND,
    page("Not found", "<p>There is no such page here.</p>"),
  )
    .into_response()
}

async fn timetable() -> Response {
  let rows = [
    ("A1", "Harbour", "07:40"),
    ("A2", "Island", "08:15"),
    ("A3", "Harbour", "09:05"),
    ("B1", "Lighthouse", "10:30"),
  ];
  let rows: String = rows
    .map(|(route, from, leaves)| format!("<tr><td>{route}<td>{from}<td>{leaves}"))
    .concat();
  let body = format!(
    "<p>The ferries sail every day from the first of December to the last of February. In a storm the boats stay in the \
     harbour, and a notice hangs at the ticket office.</p><h2>Departures</h2><table><tr><th>Route<th>From<th>Leaves\
     {rows}</table><h2>Tickets</h2><ul><li>A single trip costs 4.50.</li><li>Children under six travel free.</li></ul>\
     <p>The same as a file: <a href='/csv'>what a timetable looks like as CSV</a>.</p>"
  );
  page("Winter timetable", &body)
}

async fn tickets() -> Response {
  let body = format!(
    "<p>A single trip costs 4.50.</p><p><label>Name <input id=who></label> <label>Route <select id=route>\
     <option>A1<option>A2<option>B1</select></label> <button id=book>Book</button></p><p id=said></p>\
     <p><a href='{MAP}'>Map of the island</a></p><script>\
     book.onclick = () => {{ said.textContent = `Booked: ${{route.value}} for ${{who.value}}`; }};</script>"
  );
  page("Tickets", &body)
}

async fn map() -> Response {
  let body = format!(
    "<p>The lighthouse stands in the north, the harbour lies in the south.</p>\
     <p><a href='{TICKETS}'>Back to the tickets</a></p>"
  );
  page("Map of the island", &body)
}

async fn about_csv() -> Response {
  let body = "<p>A file of comma separated values has one record in each line. The first line can hold the names of the \
              columns.</p><h2>The last line</h2><p>The last record may or may not have a line end. Whoever reads the \
              file has to take both, or loses a record.</p><pre>route,leaves\nA1,07:40\nA2,08:15</pre>";
  page("Comma separated values", body)
}

/// One word finds nothing, so that one can see that too.
pub fn search(query: &Query) -> Found {
  if query.words.contains("nothing") {
    return Found::default();
  }
  let hits = [
    (
      ABOUT_CSV,
      "Comma separated values",
      "The last record may or may not have a line end.",
    ),
    (
      TIMETABLE,
      "Winter timetable of the ferries",
      "Departures from the harbour, the island and the lighthouse.",
    ),
    (
      "http://notes.example/last-line",
      "Why the last line of a file gets lost",
      "A loop that waits for the line end never sees the last line.",
    ),
  ];
  let hits = hits.map(|(address, title, piece)| Hit {
    title: title.into(),
    address: address.into(),
    piece: piece.into(),
  });
  Found {
    hits: hits.into(),
    said: "A reader has to take a last line with and without a line end.".into(),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn practice_sends_the_browser_nowhere_but_here() {
    let net = OnlyHere(4000);
    let [ip] = net.find("api.anthropic.com").unwrap()[..] else {
      panic!()
    };
    for address in [ip, [127, 0, 0, 1].into(), [192, 168, 1, 1].into()] {
      assert_eq!(net.reach((address, 443).into()), ([127, 0, 0, 1], 4000).into());
    }
  }
}
