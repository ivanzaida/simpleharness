use std::collections::HashMap;
use std::io;
use std::net::Ipv4Addr;
use std::time::Duration;

use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use simpleharness_link::told;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{sleep, timeout};
use url::form_urlencoded;

const PATH: &str = "/callback";
/// A browser opens connections in advance and may never use them.
const LONGEST_SILENCE: Duration = Duration::from_secs(30);
/// Cookies do not know ports: a browser sends along those of everything else that runs on this computer.
const LONGEST_REQUEST: usize = 256 * 1024;

pub type Query = HashMap<String, String>;

pub struct Reception {
  listener: TcpListener,
  address: String,
}

impl Reception {
  pub async fn open() -> io::Result<Self> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let address = format!("http://{}{PATH}", listener.local_addr()?);
    Ok(Self { listener, address })
  }

  pub fn address(&self) -> &str {
    &self.address
  }

  /// Any page and any program on this computer can send a request, so one that `read` does not take changes nothing.
  pub async fn answer<T>(self, read: impl Fn(&Query) -> Option<T>) -> (T, Visitor) {
    let mut visits = FuturesUnordered::new();
    loop {
      tokio::select! {
        visitor = self.listener.accept() => match visitor {
          Ok((stream, _)) => visits.push(visit(stream, &read)),
          Err(_) => sleep(Duration::from_millis(50)).await,
        },
        // A pattern that leaves out visits that brought nothing would switch this branch off, and those who are still
        // speaking would not be heard until somebody new comes.
        Some(answer) = visits.next() => if let Some(answer) = answer {
          return answer;
        },
      }
    }
  }
}

async fn visit<T>(mut stream: TcpStream, read: impl Fn(&Query) -> Option<T>) -> Option<(T, Visitor)> {
  let query = timeout(LONGEST_SILENCE, asked(&mut stream)).await.ok()?.ok()?;
  let visitor = Visitor(stream);
  match query.and_then(|query| read(&query)) {
    Some(answer) => Some((answer, visitor)),
    None => {
      visitor.show(Page::Unexpected).await;
      None
    }
  }
}

async fn asked(stream: &mut TcpStream) -> io::Result<Option<Query>> {
  let mut head = Vec::new();
  // All of it is read before anything is said: with something unread, Windows would throw our page away when we close.
  while !head.windows(4).any(|end| end == b"\r\n\r\n") {
    if head.len() > LONGEST_REQUEST || stream.read_buf(&mut head).await? == 0 {
      return Err(io::ErrorKind::InvalidData.into());
    }
  }
  let line = head.split(|byte| *byte == b'\r').next().unwrap_or_default();
  let line = String::from_utf8_lossy(line);
  let target = line.strip_prefix("GET ").and_then(|rest| rest.split(' ').next());
  let query = target.and_then(|target| target.strip_prefix(PATH)?.strip_prefix('?'));
  Ok(query.map(|query| form_urlencoded::parse(query.as_bytes()).into_owned().collect()))
}

pub struct Visitor(TcpStream);

#[derive(Clone, Copy)]
pub enum Page {
  SignedIn,
  NotSignedIn,
  Unexpected,
}

impl Page {
  pub fn drawn(self) -> (&'static str, String) {
    let (status, title, text) = match self {
      Self::SignedIn => ("200 OK", told!("page.signed_in"), told!("page.close")),
      Self::NotSignedIn => ("200 OK", told!("page.not_signed_in"), told!("page.close_and_see_why")),
      Self::Unexpected => (
        "400 Bad Request",
        told!("page.nothing_happened"),
        told!("page.close_unexpected"),
      ),
    };
    let body = format!(
      "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>{title}</title>\
       <style>:root{{color-scheme:light dark}}body{{font:16px system-ui;margin:20vh auto;max-width:28em;padding:0 1em}}\
       h1{{font-size:1.4em}}</style><h1>{title}</h1><p>{text}</p></html>"
    );
    (status, body)
  }
}

impl Visitor {
  pub async fn show(mut self, page: Page) {
    let (status, body) = page.drawn();
    let answer = format!(
      "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\
       Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\nReferrer-Policy: no-referrer\r\n\
       Connection: close\r\n\r\n{body}",
      body.len()
    );
    let _ = timeout(LONGEST_SILENCE, async {
      self.0.write_all(answer.as_bytes()).await?;
      self.0.shutdown().await
    })
    .await;
  }
}
