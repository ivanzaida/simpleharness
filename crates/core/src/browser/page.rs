use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{OwnedSemaphorePermit, mpsc, watch};
use tokio::time::{Instant, sleep_until, timeout, timeout_at};
use tokio_util::task::AbortOnDropHandle;
use url::Url;

use super::devtools::{CallError, Devtools, Event};
use super::gate::{self, Failure, Gate, Net, Way, Zone};
use super::{BrowserError, Lease};

/// A page that keeps a connection open, as many do, counts as loaded after this.
const NEARLY: Duration = Duration::from_secs(2);
const ANSWERING: Duration = Duration::from_secs(8);
const MOST_UNPACKED: u64 = 64 * 1024 * 1024;
const LARGEST_DOCUMENT: u64 = 12 * 1024 * 1024;
const MOST_STEPS: usize = 10;
const PIECE: usize = 64 * 1024;
/// The browser may write six letters for each byte, and [`Devtools`] reads no message of over 32 MB.
const DECODED_AT_ONCE: usize = 2 * 1024 * 1024;

const SNAPSHOT: &str = include_str!("snapshot.js");
const QUIET: &str = include_str!("quiet.js");
const REFUSE_COOKIES: &str = include_str!("refuse_cookies.js");

#[derive(Debug, thiserror::Error)]
pub enum PageError {
  #[error(transparent)]
  Browser(#[from] BrowserError),
  #[error("There is no host `{0}`. Check the address.")]
  NoSuchHost(String),
  #[error(
    "`{host}` leads to {address}, which is on this computer or in the local network, and anybody could let a name on the \
     web lead there. Ask for the address itself instead, such as `http://{address}/`, so that the user sees what is read."
  )]
  Disguised { host: String, address: String },
  /// The address is the page's own words, so it is not in the sentence.
  #[error("The page led to another host. That was not followed.")]
  Elsewhere(Box<Url>),
  #[error("`{host}` was not reached: {why}.")]
  Unreachable { host: String, why: String },
  #[error(
    "The certificate of `{host}` is not valid: {why}. The page was not opened, and there is no way around that here."
  )]
  Certificate { host: String, why: &'static str },
  #[error("`{0}` took too long to answer. Try it again later, or take another source.")]
  TooSlow(String),
  #[error("`{0}` sends its visitors round in circles, so there is no page to read.")]
  Circles(String),
  #[error("`{host}` answered with status {status} and nothing else.")]
  Empty { host: String, status: u16 },
  #[error("The page broke the browser that opened it. It is too large, or made so that it cannot be shown.")]
  Broke,
  #[error("The scripts of the page never stopped working, so it could not be read.")]
  Busy,
  #[error("The page of `{host}` could not be opened: {why}.")]
  Other { host: String, why: String },
}

impl From<CallError> for PageError {
  fn from(error: CallError) -> Self {
    BrowserError::from(error).into()
  }
}

struct Site {
  asked: Url,
  also: Option<String>,
}

impl Site {
  fn holds(&self, to: &Url) -> bool {
    let ports = (self.asked.port_or_known_default(), to.port_or_known_default());
    let same_way = to.scheme() == self.asked.scheme() && ports.0 == ports.1;
    let safer = self.asked.scheme() == "http" && to.scheme() == "https" && ports == (Some(80), Some(443));
    let no_name = to.username().is_empty() && to.password().is_none();
    let also = to.scheme() == "https" && to.port().is_none() && self.also.as_deref() == to.host_str();
    no_name && (also || (to.host() == self.asked.host() && (same_way || safer)))
  }
}

#[derive(Clone, Default)]
struct Seen {
  status: Option<u16>,
  documents: Vec<String>,
  loaded: bool,
  nearly_quiet: Option<Instant>,
  quiet: bool,
  steps: usize,
  elsewhere: Option<Url>,
  file: Option<File>,
  unpacked: u64,
  document_unpacked: u64,
  too_much: bool,
  broke: bool,
}

impl Seen {
  fn document(&self) -> &str {
    self.documents.last().map_or("", String::as_str)
  }
}

#[derive(Clone, Debug)]
pub struct File {
  pub status: u16,
  /// In small letters and without parameters. Empty if the server did not say.
  pub media_type: String,
  pub charset: Option<String>,
  request: String,
}

pub enum Arrived {
  /// `whole` is false if the page never became quiet, or loaded more than it may.
  Page {
    status: u16,
    whole: bool,
  },
  File(File),
}

#[derive(Debug, Deserialize)]
pub struct Snapshot {
  pub address: Url,
  pub title: String,
  pub html: String,
  pub cut: bool,
  pub frames: Vec<String>,
  pub robot_check: bool,
}

pub struct Page {
  site: Arc<Site>,
  session: String,
  frame: String,
  seen: watch::Receiver<Seen>,
  deadline: Instant,
  _watching: AbortOnDropHandle<()>,
  _context: Context,
  gate: Gate,
  lease: Lease,
  _place: OwnedSemaphorePermit,
}

struct Context {
  devtools: Arc<Devtools>,
  id: String,
}

impl Drop for Context {
  fn drop(&mut self) {
    let end = json!({"browserContextId": self.id});
    drop(self.devtools.call(None, "Target.disposeBrowserContext", end));
  }
}

pub(super) async fn way(address: &Url, net: Option<&dyn Net>) -> Result<Way, PageError> {
  let host = address.host_str().unwrap_or_default().to_owned();
  let port = address.port_or_known_default().unwrap_or(80);
  match gate::way(&host, port, net).await {
    // Allowed with `https`: the certificate proves that what answers belongs to the name.
    Ok((way, ip)) if way.zone() < Zone::World && address.scheme() == "http" && gate::anybodys(&host) => {
      let address = match (ip, address.port()) {
        (_, Some(port)) => std::net::SocketAddr::new(ip, port).to_string(),
        (IpAddr::V6(ip), None) => format!("[{ip}]"),
        (ip, None) => ip.to_string(),
      };
      Err(PageError::Disguised { host, address })
    }
    Ok((way, _)) => Ok(way),
    Err(failure) => Err(unreachable(host, failure)),
  }
}

fn unreachable(host: String, failure: Failure) -> PageError {
  let why = match failure {
    Failure::NotFound => return PageError::NoSuchHost(host),
    Failure::TooSlow => return PageError::TooSlow(host),
    Failure::Near(address) => {
      format!("it leads to {address} now, which is on this computer or in the local network")
    }
    Failure::Moved(address) => format!("it leads to {address} now, which is not where it was a moment ago"),
    Failure::Refused => {
      "nothing listens at that port. If it is a server of the project, it may have to be started".into()
    }
    Failure::TooMuch => "the page had loaded too much before".into(),
    Failure::Other(why) => why,
  };
  PageError::Unreachable { host, why }
}

impl Page {
  pub(super) async fn open(
    lease: Lease,
    place: OwnedSemaphorePermit,
    gate: Gate,
    address: &Url,
    also: Option<&str>,
    loading: Duration,
  ) -> Result<Self, PageError> {
    let devtools = lease.devtools().clone();
    let context = json!({
      "disposeOnDetach": true,
      "proxyServer": format!("socks5://127.0.0.1:{}", gate.port()),
      // Without it the browser goes past the proxy to this computer.
      "proxyBypassList": "<-loopback>",
    });
    let context = devtools.call(None, "Target.createBrowserContext", context).await?;
    let context = Context {
      devtools: devtools.clone(),
      id: text(&context, "browserContextId"),
    };
    let deny = json!({"behavior": "deny", "browserContextId": context.id});
    devtools.call(None, "Browser.setDownloadBehavior", deny).await?;
    let target = json!({"url": "about:blank", "browserContextId": context.id});
    let target = devtools.call(None, "Target.createTarget", target).await?;
    // The page's outermost frame has the same name.
    let frame = text(&target, "targetId");
    let attach = json!({"targetId": frame, "flatten": true});
    let attached = devtools.call(None, "Target.attachToTarget", attach).await?;
    let session = text(&attached, "sessionId");

    let site = Arc::new(Site {
      asked: address.clone(),
      also: also.map(Into::into),
    });
    let (told, seen) = watch::channel(Seen::default());
    let watcher = Watcher {
      devtools: devtools.clone(),
      session: session.clone(),
      frame: frame.clone(),
      site: site.clone(),
      seen: told,
    };
    let page = Self {
      site,
      frame,
      seen,
      deadline: Instant::now() + loading,
      _watching: AbortOnDropHandle::new(tokio::spawn(watcher.watch(devtools.listen(&session)))),
      session,
      _context: context,
      gate,
      lease,
      _place: place,
    };
    let mut stopped = vec![
      json!({"resourceType": "Document"}),
      json!({"resourceType": "Document", "requestStage": "Response"}),
    ];
    stopped.extend(["Image", "Media", "Font"].map(|kind| json!({"resourceType": kind})));
    let ready = [
      page.call("Page.enable", json!({})),
      page.call("Page.setLifecycleEventsEnabled", json!({"enabled": true})),
      // Another page that is made ready behind this one could take its place without a request.
      page.call("Page.setPrerenderingAllowed", json!({"isAllowed": false})),
      page.call("Inspector.enable", json!({})),
      page.call("Network.enable", json!({})),
      page.call("Network.setBypassServiceWorker", json!({"bypass": true})),
      page.call("Fetch.enable", json!({"patterns": stopped, "handleAuthRequests": true})),
    ];
    for done in ready {
      done.await?;
    }
    Ok(page)
  }

  fn call(&self, method: &'static str, params: Value) -> impl Future<Output = Result<Value, CallError>> + Send + use<> {
    self.lease.devtools().call(Some(&self.session), method, params)
  }

  fn host(&self) -> String {
    self.site.asked.host_str().unwrap_or_default().into()
  }

  pub(super) async fn go(&self) -> Result<Arrived, PageError> {
    let mut seen = self.seen.clone();
    let went = tokio::select! {
      went = self.call("Page.navigate", json!({"url": self.site.asked})) => went?,
      file = seen.wait_for(|seen| seen.file.is_some()) => {
        let file = file.map_err(|_| BrowserError::Gone)?.file.clone();
        return Ok(Arrived::File(file.expect("waited for it")));
      }
      () = sleep_until(self.deadline) => return Err(PageError::TooSlow(self.host())),
    };
    let error = text(&went, "errorText");
    if !error.is_empty() {
      return Err(self.not_opened(&error));
    }
    let document = text(&went, "loaderId");
    let shown = seen.wait_for(|seen| seen.documents.contains(&document));
    timeout_at(self.deadline, shown)
      .await
      .map_err(|_| PageError::TooSlow(self.host()))?
      .map_err(|_| BrowserError::Gone)?;
    let whole = self.quiet().await?;
    let status = self.seen.borrow().status.unwrap_or(200);
    Ok(Arrived::Page { status, whole })
  }

  pub async fn refuse_cookies(&self) -> Result<bool, PageError> {
    let before = self.seen.borrow().documents.len();
    if self.run(REFUSE_COOKIES).await? != json!(true) {
      return Ok(false);
    }
    let mut seen = self.seen.clone();
    let next = seen.wait_for(|seen| seen.documents.len() > before);
    let _ = timeout(ANSWERING, next).await;
    self.quiet().await?;
    Ok(true)
  }

  pub fn elsewhere(&self) -> Option<Url> {
    self.seen.borrow().elsewhere.clone()
  }

  async fn quiet(&self) -> Result<bool, PageError> {
    let mut seen = self.seen.clone();
    loop {
      let ready = {
        let seen = seen.borrow_and_update();
        if seen.broke {
          return Err(PageError::Broke);
        }
        if seen.too_much {
          return Ok(false);
        }
        let nearly = seen.nearly_quiet.filter(|_| seen.loaded).map(|since| since + NEARLY);
        if seen.quiet { Some(Instant::now()) } else { nearly }
      };
      match ready {
        Some(ready) if ready <= Instant::now() => {
          let shown = seen.borrow().documents.len();
          let another = |seen: &Seen| seen.documents.len() > shown;
          match timeout_at(self.deadline, self.evaluate(QUIET)).await {
            Err(_) => break,
            Ok(Err(CallError::Gone)) => return Err(BrowserError::Gone.into()),
            Ok(Ok(_)) if !another(&seen.borrow()) => return Ok(true),
            Ok(Ok(_)) => {}
            // The script broke off because another document takes the place, which is told about in a moment.
            Ok(Err(_)) => {
              if timeout(NEARLY, seen.wait_for(another)).await.is_err() {
                return Ok(true);
              }
            }
          }
        }
        _ if self.deadline <= Instant::now() => break,
        _ => {
          let until = ready.unwrap_or(self.deadline).min(self.deadline);
          let changed = timeout_at(until, seen.changed()).await;
          if let Ok(Err(_)) = changed {
            return Err(BrowserError::Gone.into());
          }
        }
      }
    }
    // Its own scripts may be what it waits for, and they would keep ours waiting too.
    self.interrupt();
    Ok(false)
  }

  pub async fn snapshot(&self) -> Result<Snapshot, PageError> {
    let taken = self.run(SNAPSHOT).await?;
    let taken = Snapshot::deserialize(taken).map_err(|error| {
      tracing::warn!(error = begin(&error.to_string()), "a page was not understood");
      PageError::Other {
        host: self.host(),
        why: "what it shows was not understood".into(),
      }
    })?;
    if self.site.holds(&taken.address) {
      Ok(taken)
    } else {
      Err(PageError::Elsewhere(taken.address.into()))
    }
  }

  async fn run(&self, script: &str) -> Result<Value, PageError> {
    let mut stopped = false;
    loop {
      if self.seen.borrow().broke {
        return Err(PageError::Broke);
      }
      let mut seen = self.seen.clone();
      let broke = seen.wait_for(|seen| seen.broke);
      tokio::select! {
        ran = timeout(ANSWERING, self.evaluate(script)) => match ran {
          Ok(ran) => return Ok(ran?),
          Err(_) if stopped => return Err(PageError::Busy),
          Err(_) => {
            stopped = true;
            self.interrupt();
          }
        },
        broke = broke => drop(broke.map_err(|_| BrowserError::Gone)?),
      }
    }
  }

  fn interrupt(&self) {
    drop(self.call("Page.stopLoading", json!({})));
    drop(self.call("Runtime.terminateExecution", json!({})));
  }

  async fn evaluate(&self, script: &str) -> Result<Value, CallError> {
    let world = json!({"frameId": self.frame, "worldName": "simpleharness"});
    let world = self.call("Page.createIsolatedWorld", world).await?;
    let mut ran = self
      .call(
        "Runtime.evaluate",
        json!({
          "expression": script,
          "contextId": world["executionContextId"],
          "returnByValue": true,
          "awaitPromise": true,
        }),
      )
      .await?;
    match ran.get("exceptionDetails") {
      None => Ok(ran["result"]["value"].take()),
      Some(wrong) => {
        tracing::warn!(error = begin(&wrong.to_string()), "a script of ours failed in a page");
        Err(CallError::Refused {
          method: "Runtime.evaluate",
          message: "a script failed in this page".into(),
        })
      }
    }
  }

  /// With `true` if the file goes on after these bytes.
  pub async fn take(
    &self,
    file: &File,
    most: usize,
    wanted: impl Fn(&[u8]) -> bool,
  ) -> Result<(Vec<u8>, bool), PageError> {
    let stream = json!({"requestId": file.request});
    let stream = self.call("Fetch.takeResponseBodyAsStream", stream);
    let stream = timeout_at(self.deadline, stream).await;
    let stream = stream.map_err(|_| PageError::TooSlow(self.host()))??;
    let stream = text(&stream, "stream");
    let mut bytes = Vec::new();
    loop {
      let piece = self.call("IO.read", json!({"handle": stream, "size": PIECE}));
      let Ok(piece) = timeout_at(self.deadline, piece).await else {
        return Ok((bytes, true));
      };
      let piece = match piece {
        Ok(piece) => piece,
        // The connection broke in the middle.
        Err(CallError::Refused { .. }) if !bytes.is_empty() => return Ok((bytes, true)),
        Err(error) => return Err(error.into()),
      };
      let data = piece["data"].as_str().unwrap_or_default();
      if piece["base64Encoded"] == true {
        let data = BASE64_STANDARD.decode(data).map_err(|error| PageError::Other {
          host: self.host(),
          why: error.to_string(),
        })?;
        bytes.extend(data);
      } else {
        bytes.extend(data.as_bytes());
      }
      if piece["eof"] == true && bytes.len() <= most {
        return Ok((bytes, false));
      }
      if bytes.len() > most || !wanted(&bytes[..bytes.len().min(PIECE)]) {
        bytes.truncate(most);
        return Ok((bytes, true));
      }
    }
  }

  pub async fn decode(&self, bytes: &[u8], charset: &str) -> Result<String, PageError> {
    // The file was asked for in place of a page, and no script runs while the browser still waits for that.
    drop(self.call("Page.stopLoading", json!({})));
    let mut decoded = String::new();
    let mut pieces = bytes.chunks(DECODED_AT_ONCE).enumerate().peekable();
    while let Some((at, piece)) = pieces.next() {
      // A letter can begin in one piece and end in the next, so the decoder stays in our world of this empty page.
      let script = format!(
        "(() => {{
          if ({}) {{
            try {{ globalThis.decoder = new TextDecoder({}); }} catch {{ globalThis.decoder = new TextDecoder('windows-1252'); }}
          }}
          const bytes = Uint8Array.from(atob({}), (letter) => letter.charCodeAt(0));
          return globalThis.decoder.decode(bytes, {{ stream: {} }});
        }})()",
        at == 0,
        json!(charset),
        json!(BASE64_STANDARD.encode(piece)),
        pieces.peek().is_some(),
      );
      // Never twice, as `run` may do: the decoder would have the piece already.
      let text = timeout(ANSWERING, self.evaluate(&script)).await;
      decoded += text.map_err(|_| PageError::Busy)??.as_str().unwrap_or_default();
    }
    Ok(decoded)
  }

  fn not_opened(&self, error: &str) -> PageError {
    let seen = self.seen.borrow();
    if let Some(to) = &seen.elsewhere {
      return PageError::Elsewhere(to.clone().into());
    }
    let host = self.host();
    if seen.steps > MOST_STEPS {
      return PageError::Circles(host);
    }
    let port = self.site.asked.port_or_known_default().unwrap_or(80);
    let failure = self.gate.failure(&host, port).or_else(|| self.gate.failure(&host, 443));
    let why = error.strip_prefix("net::ERR_").unwrap_or(error);
    if let (true, Some(failure)) = (why.starts_with("SOCKS") || why.starts_with("PROXY"), failure) {
      return unreachable(host, failure);
    }
    let certificate = |why| PageError::Certificate {
      host: host.clone(),
      why,
    };
    match why {
      "CERT_DATE_INVALID" => certificate("it has expired, or is not valid yet"),
      "CERT_COMMON_NAME_INVALID" => certificate("it was made for another name"),
      "CERT_AUTHORITY_INVALID" => certificate("nobody this computer trusts has signed it"),
      "CERT_REVOKED" => certificate("it was revoked"),
      why if why.starts_with("CERT_") => certificate("the browser does not accept it"),
      "TOO_MANY_REDIRECTS" => PageError::Circles(host),
      "TIMED_OUT" | "CONNECTION_TIMED_OUT" => PageError::TooSlow(host),
      "SSL_PROTOCOL_ERROR" => PageError::Unreachable {
        host,
        why: "it does not speak https there. Try the address with `http://`".into(),
      },
      "UNSAFE_PORT" => PageError::Unreachable {
        host,
        why: "browsers open no page at that port".into(),
      },
      "EMPTY_RESPONSE" | "CONNECTION_CLOSED" | "CONNECTION_RESET" => PageError::Unreachable {
        host,
        why: "it closed the connection without an answer".into(),
      },
      _ if let Some(status) = seen.status => PageError::Empty { host, status },
      _ => PageError::Other {
        host,
        why: why.replace('_', " ").to_lowercase(),
      },
    }
  }
}

/// An error may quote the page, so it goes into the log and never to the model.
fn begin(error: &str) -> &str {
  &error[..error.floor_char_boundary(500)]
}

fn text(answer: &Value, name: &str) -> String {
  answer[name].as_str().unwrap_or_default().into()
}

struct Watcher {
  devtools: Arc<Devtools>,
  session: String,
  frame: String,
  site: Arc<Site>,
  seen: watch::Sender<Seen>,
}

impl Watcher {
  async fn watch(self, mut events: mpsc::UnboundedReceiver<Event>) {
    while let Some(Event { method, params }) = events.recv().await {
      match method.as_str() {
        "Fetch.requestPaused" => self.paused(&params),
        "Fetch.authRequired" => self.tell(
          "Fetch.continueWithAuth",
          json!({"requestId": params["requestId"], "authChallengeResponse": {"response": "CancelAuth"}}),
        ),
        "Page.javascriptDialogOpening" => self.tell("Page.handleJavaScriptDialog", json!({"accept": false})),
        "Page.lifecycleEvent" if params["frameId"] == *self.frame => self.lives(&params),
        "Network.dataReceived" => self.loads(&params),
        "Inspector.targetCrashed" => self.seen.send_modify(|seen| seen.broke = true),
        _ => {}
      }
    }
  }

  fn tell(&self, method: &'static str, params: Value) {
    drop(self.devtools.call(Some(&self.session), method, params));
  }

  fn loads(&self, params: &Value) {
    let more = params["dataLength"].as_u64().unwrap_or(0);
    self.seen.send_if_modified(|seen| {
      seen.unpacked += more;
      // The request for a document has the document's name.
      if params["requestId"] == *seen.document() {
        seen.document_unpacked += more;
      }
      let too_much = seen.unpacked > MOST_UNPACKED || seen.document_unpacked > LARGEST_DOCUMENT;
      let first = too_much && !seen.too_much;
      seen.too_much = too_much;
      if first {
        self.tell("Page.stopLoading", json!({}));
      }
      first
    });
  }

  fn lives(&self, params: &Value) {
    let document = text(params, "loaderId");
    let now = Instant::now();
    self.seen.send_modify(|seen| match params["name"].as_str() {
      Some("init") => {
        seen.documents.push(document);
        (seen.loaded, seen.nearly_quiet, seen.quiet) = (false, None, false);
      }
      // The empty page that a tab begins with has a life too.
      _ if seen.document() != document => {}
      Some("load") => seen.loaded = true,
      Some("networkAlmostIdle") => seen.nearly_quiet = Some(now),
      Some("networkIdle") => seen.quiet = true,
      _ => {}
    });
  }

  fn paused(&self, params: &Value) {
    let id = json!({"requestId": params["requestId"]});
    let go_on = || self.tell("Fetch.continueRequest", id.clone());
    // With `Aborted` the browser shows no error page: what was there stays.
    let stop = || {
      self.tell(
        "Fetch.failRequest",
        json!({"requestId": params["requestId"], "errorReason": "Aborted"}),
      );
    };
    if params["resourceType"] != "Document" || params["frameId"] != *self.frame {
      return stop();
    }
    if params.get("responseErrorReason").is_some() {
      return go_on();
    }
    if let Some(status) = params["responseStatusCode"].as_u64() {
      let status = u16::try_from(status).unwrap_or_default();
      if (300..400).contains(&status) {
        return go_on();
      }
      return match file(params, status) {
        None => {
          self.seen.send_modify(|seen| seen.status = Some(status));
          go_on();
        }
        // A page that is shown already does not hand out files.
        Some(_) if self.seen.borrow().status.is_some() => stop(),
        Some(file) => self.seen.send_modify(|seen| seen.file = Some(file)),
      };
    }
    let to = params["request"]["url"].as_str().unwrap_or_default();
    let to = to.to_owned() + params["request"]["urlFragment"].as_str().unwrap_or_default();
    let Ok(to) = Url::parse(&to) else { return stop() };
    if self.site.holds(&to) {
      self.seen.send_modify(|seen| seen.steps += 1);
      if self.seen.borrow().steps <= MOST_STEPS {
        return go_on();
      }
    } else {
      self.seen.send_modify(|seen| {
        seen.elsewhere.get_or_insert(to);
      });
    }
    stop();
  }
}

fn file(params: &Value, status: u16) -> Option<File> {
  let header = |name: &str| {
    let headers = params["responseHeaders"].as_array()?;
    let named = |header: &&Value| {
      header["name"]
        .as_str()
        .is_some_and(|given| given.eq_ignore_ascii_case(name))
    };
    headers.iter().find(named)?["value"].as_str()
  };
  let given = header("content-type").unwrap_or_default().to_ascii_lowercase();
  let mut parts = given.split(';').map(str::trim);
  let media_type = parts.next().unwrap_or_default().to_owned();
  let to_save =
    header("content-disposition").is_some_and(|how| how.trim_start().to_ascii_lowercase().starts_with("attachment"));
  let page = ["text/html", "application/xhtml+xml"].contains(&media_type.as_str());
  if (page && !to_save) || [204, 205].contains(&status) {
    return None;
  }
  let charset = parts.find_map(|part| part.strip_prefix("charset="));
  Some(File {
    status,
    media_type,
    charset: charset.map(|name| name.trim_matches('"').into()),
    request: text(params, "requestId"),
  })
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn web_page_stays_at_its_site() {
    let site = |asked: &str| Site {
      asked: Url::parse(asked).unwrap(),
      also: Some("consent.example.org".into()),
    };
    let holds = |asked: &str, to: &str| site(asked).holds(&Url::parse(to).unwrap());
    for (asked, to) in [
      ("https://example.com/a", "https://example.com/b?c#d"),
      ("https://example.com/", "https://EXAMPLE.com:443/"),
      ("http://example.com/", "https://example.com/"),
      ("http://localhost:3000/", "http://localhost:3000/login"),
      ("https://example.com/", "https://consent.example.org/ask"),
    ] {
      assert!(holds(asked, to), "{asked} {to}");
    }
    for (asked, to) in [
      ("https://example.com/", "https://www.example.com/"),
      ("https://example.com/", "https://example.com.evil.org/"),
      ("https://example.com/", "http://example.com/"),
      ("https://example.com/", "https://example.com:8443/"),
      ("http://localhost:3000/", "https://localhost/"),
      ("http://localhost:3000/", "http://localhost:3001/"),
      ("http://localhost:3000/", "http://127.0.0.1:3000/"),
      ("https://example.com/", "https://me:secret@example.com/"),
      ("https://example.com/", "http://consent.example.org/"),
      ("https://example.com/", "about:blank"),
      ("https://example.com/", "data:text/html,hi"),
    ] {
      assert!(!holds(asked, to), "{asked} {to}");
    }
  }

  #[test]
  fn web_page_knows_a_file_by_its_headers() {
    let with = |headers: Value| file(&json!({"requestId": "7", "responseHeaders": headers}), 200);
    let named = |value: &str| with(json!([{"name": "Content-Type", "value": value}]));
    assert!(named("text/html; charset=utf-8").is_none());
    assert!(named("application/xhtml+xml").is_none());
    let text = named("Text/Plain; Charset=\"ISO-8859-1\"").unwrap();
    assert_eq!(
      (text.media_type.as_str(), text.charset.as_deref()),
      ("text/plain", Some("iso-8859-1"))
    );
    assert_eq!(with(json!([])).unwrap().media_type, "");
    let saved = with(json!([
      {"name": "content-type", "value": "text/html"},
      {"name": "content-disposition", "value": "Attachment; filename=a.html"},
    ]));
    assert_eq!(saved.unwrap().media_type, "text/html");
  }
}
