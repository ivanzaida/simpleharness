use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;
use tokio_util::task::AbortOnDropHandle;
use url::Url;

use super::super::context::{Context, Opened, text};
use super::super::devtools::{CallError, Devtools, Event};
use super::super::gate::{Failure, Gate};
use super::super::page::{Site, file};
use super::SETTLING;
use super::notes::Notes;

/// A request of a page's own script that takes longer is one that waits for news and never ends.
const FETCHING: Duration = Duration::from_secs(2);
const SETTING_OUT: Duration = Duration::from_secs(1);

/// Dropping it closes the page, and what that had in its memory is gone.
pub struct View {
  pub devtools: Arc<Devtools>,
  pub target: String,
  pub session: String,
  pub seen: Arc<watch::Sender<Seen>>,
  _watching: AbortOnDropHandle<()>,
}

#[derive(Default)]
pub struct Seen {
  /// Without a script at work nobody can be asked, so nothing goes anywhere else.
  pub attended: bool,
  /// `None` before the first address.
  pub site: Option<Site>,
  pub address: String,
  pub documents_shown: u64,
  document: String,
  pub loaded: bool,
  /// It was waited for in vain, and would be again after each press.
  pub is_restless: bool,
  pub unsettled_since: Option<Instant>,
  pub is_error_page: bool,
  pub status: Option<u16>,
  pub kind_of_file: Option<String>,
  /// The page is on its way to another document, which is worth waiting for until then.
  pub leaving: Option<Instant>,
  /// The address that was asked for another document and has not answered yet. Until it has, the browser hands nothing on to
  /// the one that is still there.
  pub awaits: Option<Url>,
  /// It was told to go elsewhere, so it is not asked whether it wants to.
  pub told_to_leave: bool,
  pub wants: Option<Wants>,
  fetching: Vec<(String, Instant)>,
  pub broke: bool,
}

impl Seen {
  pub fn sets_out(&mut self, to: Url) {
    self.leaving = Some(Instant::now() + SETTLING);
    self.awaits = Some(to);
  }

  fn stays(&mut self) {
    self.leaving = None;
    self.awaits = None;
  }

  pub fn fetches(&self, counts: impl Fn(Instant) -> bool) -> Option<Duration> {
    let counted = self.fetching.iter().filter(|(_, since)| counts(*since));
    let left = counted.map(|(_, since)| FETCHING.saturating_sub(since.elapsed()));
    left.max().filter(|left| !left.is_zero())
  }
}

pub struct Wants {
  pub url: Url,
  /// Held by the browser until it is answered. `None` if the page is there already, which can be without a request.
  pub request: Option<Held>,
  pub posts: bool,
}

/// Dropping it stops the request, and the page stays where it is.
pub struct Held {
  devtools: Arc<Devtools>,
  session: String,
  request: Option<Value>,
}

impl Held {
  pub fn go_on(mut self) {
    if let Some(request) = self.request.take() {
      let go_on = json!({"requestId": request});
      drop(self.devtools.call(Some(&self.session), "Fetch.continueRequest", go_on));
    }
  }
}

impl Drop for Held {
  fn drop(&mut self) {
    if let Some(request) = self.request.take() {
      // With `Aborted` the browser shows no error page: what was there stays.
      let stop = json!({"requestId": request, "errorReason": "Aborted"});
      drop(self.devtools.call(Some(&self.session), "Fetch.failRequest", stop));
    }
  }
}

impl View {
  pub async fn open(
    devtools: &Arc<Devtools>,
    context: &Context,
    gate: &Arc<Gate>,
    notes: &Arc<Mutex<Notes>>,
  ) -> Result<Self, CallError> {
    let itself = devtools.listen_to_the_browser();
    let Opened { target, session } = context.page().await?;
    let seen = Arc::new(watch::Sender::new(Seen {
      attended: true,
      ..Seen::default()
    }));
    let watcher = Watcher {
      devtools: devtools.clone(),
      session: session.clone(),
      target: target.clone(),
      context: context.id.clone(),
      gate: gate.clone(),
      seen: seen.clone(),
      notes: notes.clone(),
      closed: HashSet::new(),
    };
    let view = Self {
      devtools: devtools.clone(),
      _watching: AbortOnDropHandle::new(tokio::spawn(watcher.watch(devtools.listen(&session), itself))),
      target,
      session,
      seen,
    };
    let discover = json!({"discover": true});
    devtools.call(None, "Target.setDiscoverTargets", discover).await?;
    let documents = [
      json!({"resourceType": "Document"}),
      json!({"resourceType": "Document", "requestStage": "Response"}),
    ];
    let ready = [
      view.call("Page.enable", json!({})),
      view.call("Page.setLifecycleEventsEnabled", json!({"enabled": true})),
      // Another page that is made ready behind this one could take its place without a request.
      view.call("Page.setPrerenderingAllowed", json!({"isAllowed": false})),
      view.call("Inspector.enable", json!({})),
      view.call("Network.enable", json!({})),
      view.call("Runtime.enable", json!({})),
      view.call("Log.enable", json!({})),
      // A page that answers nothing could not be told to begin with it.
      view.call("Performance.enable", json!({})),
      // Told of it, the agent gives the file in another way. Without this the browser says nothing.
      view.call("Page.setInterceptFileChooserDialog", json!({"enabled": true})),
      // Otherwise a page that is behind another one believes that nobody looks at it.
      view.call("Emulation.setFocusEmulationEnabled", json!({"enabled": true})),
      view.call(
        "Fetch.enable",
        json!({"patterns": documents, "handleAuthRequests": true}),
      ),
    ];
    for done in ready {
      done.await?;
    }
    Ok(view)
  }

  pub fn call(
    &self,
    method: &'static str,
    params: Value,
  ) -> impl Future<Output = Result<Value, CallError>> + Send + use<> {
    self.devtools.call(Some(&self.session), method, params)
  }

  pub fn interrupt(&self) {
    drop(self.call("Page.stopLoading", json!({})));
    drop(self.call("Runtime.terminateExecution", json!({})));
  }
}

impl Drop for View {
  fn drop(&mut self) {
    // One that never lets go would not hear that it is to be closed.
    drop(self.call("Page.crash", json!({})));
    drop(
      self
        .devtools
        .call(None, "Target.closeTarget", json!({"targetId": self.target})),
    );
  }
}

struct Watcher {
  devtools: Arc<Devtools>,
  session: String,
  target: String,
  context: String,
  gate: Arc<Gate>,
  seen: Arc<watch::Sender<Seen>>,
  notes: Arc<Mutex<Notes>>,
  closed: HashSet<String>,
}

impl Watcher {
  async fn watch(mut self, mut events: mpsc::UnboundedReceiver<Event>, mut itself: mpsc::UnboundedReceiver<Event>) {
    loop {
      tokio::select! {
        event = events.recv() => match event {
          Some(event) => self.hear(&event),
          None => return,
        },
        Some(event) = itself.recv() => self.hear_of_the_browser(&event),
      }
    }
  }

  fn notes(&self) -> MutexGuard<'_, Notes> {
    self.notes.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn tell(&self, method: &'static str, params: Value) {
    drop(self.devtools.call(Some(&self.session), method, params));
  }

  fn hear_of_the_browser(&mut self, Event { method, params }: &Event) {
    match method.as_str() {
      "Target.targetCreated" => {
        let of = &params["targetInfo"];
        let target = text(of, "targetId");
        let is_window = of["type"] == "page" && of["browserContextId"] == *self.context && target != self.target;
        if is_window && self.closed.insert(target.clone()) {
          // It lies over this page, which then gets no press any more.
          let close = json!({"targetId": target});
          drop(self.devtools.call(None, "Target.closeTarget", close));
        }
      }
      // The page itself tells it only the first time.
      "Target.targetCrashed" if params["targetId"] == *self.target => self.breaks(),
      _ => {}
    }
  }

  fn breaks(&self) {
    self.seen.send_modify(|seen| seen.broke = true);
  }

  fn hear(&self, Event { method, params }: &Event) {
    let is_outermost = || params["frameId"] == *self.target;
    match method.as_str() {
      "Fetch.requestPaused" => self.paused(params),
      "Fetch.authRequired" => self.tell(
        "Fetch.continueWithAuth",
        json!({"requestId": params["requestId"], "authChallengeResponse": {"response": "CancelAuth"}}),
      ),
      "Page.frameNavigated" => {
        let frame = &params["frame"];
        if frame["id"] == *self.target {
          self.shows(frame);
        }
      }
      "Page.navigatedWithinDocument" if is_outermost() => {
        let address = text(params, "url");
        self.seen.send_modify(|seen| seen.address = address);
      }
      "Page.lifecycleEvent" if is_outermost() => self.lives(params),
      "Page.frameRequestedNavigation" if is_outermost() && params["disposition"] == "currentTab" => {
        let url = text(params, "url");
        if ["http:", "https:"].iter().any(|web| url.starts_with(web)) {
          self.seen.send_modify(|seen| {
            seen.leaving.get_or_insert_with(|| Instant::now() + SETTING_OUT);
          });
        } else if !["about:", "blob:", "data:", "javascript:"]
          .iter()
          .any(|own| url.starts_with(own))
        {
          self.notes().note(format!(
            "The page wanted to start another program with the address {}. Nothing was started.",
            Notes::short(&url)
          ));
        }
      }
      "Page.frameStoppedLoading" if is_outermost() => self.seen.send_modify(Seen::stays),
      "Page.javascriptDialogOpening" => self.asks(params),
      "Page.windowOpen" => self.notes().note(format!(
        "The page wanted a new window for {}. There are none here: what is in it can be opened with `page.goto`.",
        Notes::short(&text(params, "url"))
      )),
      "Page.fileChooserOpened" => self.notes().note(
        "The page wanted to have a file chosen in a dialog. There is none here: give its field the file with \
         `page.setInputFiles`."
          .into(),
      ),
      "Page.downloadWillBegin" => self.notes().note(format!(
        "The page wanted to hand out the file {}. Nothing is downloaded here.",
        Notes::short(&text(params, "suggestedFilename"))
      )),
      "Network.requestWillBeSent" if ["XHR", "Fetch"].iter().any(|kind| params["type"] == *kind) => {
        let request = text(params, "requestId");
        self
          .seen
          .send_modify(|seen| seen.fetching.push((request, Instant::now())));
      }
      "Network.loadingFinished" | "Network.loadingFailed" => {
        let ended = &params["requestId"];
        self.seen.send_if_modified(|seen| {
          let before = seen.fetching.len();
          seen.fetching.retain(|(request, _)| ended != request);
          seen.fetching.len() < before
        });
      }
      "Runtime.consoleAPICalled" | "Runtime.exceptionThrown" | "Log.entryAdded" => {
        let why = |url: &str| self.not_reached(url);
        self.notes().complain(method, params, why);
      }
      "Inspector.targetCrashed" | "Inspector.detached" => self.breaks(),
      _ => {}
    }
  }

  /// The browser says only that its way out was closed.
  fn not_reached(&self, url: &str) -> Option<&'static str> {
    let url = Url::parse(url).ok()?;
    let failure = self.gate.failure(url.host_str()?, url.port_or_known_default()?)?;
    Some(match failure {
      Failure::Offline => "no connection to the internet",
      Failure::NotFound => "there is no such host",
      Failure::Near(_) | Failure::Moved(_) => {
        "it leads to this computer or into the local network, which a page from outside does not get at"
      }
      Failure::Refused => "nothing listens at that port",
      Failure::TooSlow => "it took too long to answer",
      Failure::TooMuch => "the page had loaded too much before",
      Failure::Other(_) => return None,
    })
  }

  fn shows(&self, frame: &Value) {
    let address = text(frame, "url") + frame["urlFragment"].as_str().unwrap_or_default();
    let parsed = Url::parse(&address).ok();
    let strayed = parsed.filter(|url| ["http", "https"].contains(&url.scheme()));
    self.seen.send_modify(|seen| {
      seen.documents_shown += 1;
      seen.stays();
      seen.is_error_page = frame.get("unreachableUrl").is_some();
      seen.address = match frame["unreachableUrl"].as_str() {
        Some(wanted) => wanted.into(),
        None => address,
      };
      // Back to a page of before, or by a worker of the page itself, for that needs no request.
      let is_elsewhere = |url: &Url| seen.site.as_ref().is_none_or(|site| !site.holds(url));
      if let Some(url) = strayed.filter(is_elsewhere) {
        self.wants(
          seen,
          Wants {
            url,
            request: None,
            posts: false,
          },
        );
      }
    });
  }

  fn lives(&self, params: &Value) {
    let document = text(params, "loaderId");
    self.seen.send_modify(|seen| match params["name"].as_str() {
      Some("init") => {
        seen.document = document;
        seen.loaded = false;
        seen.is_restless = false;
        seen.fetching.clear();
      }
      Some("load") if seen.document == document => seen.loaded = true,
      _ => {}
    });
  }

  fn asks(&self, params: &Value) {
    let kind = text(params, "type");
    let leaves = kind == "beforeunload" && self.seen.borrow().told_to_leave;
    self.tell("Page.handleJavaScriptDialog", json!({"accept": leaves}));
    let words = Notes::short(&text(params, "message"));
    self.notes().note(match (kind.as_str(), leaves) {
      ("beforeunload", true) => "The page asked whether it may be left, and was left.".into(),
      ("beforeunload", false) => "The page asked whether it may be left, and got \"Cancel\" as an answer.".into(),
      ("alert", _) => format!("The page said in a dialog: {words}"),
      _ => format!("The page asked in a dialog, and got \"Cancel\" as an answer: {words}"),
    });
  }

  fn wants(&self, seen: &mut Seen, wants: Wants) {
    if seen.attended {
      seen.wants = Some(wants);
      return;
    }
    if wants.request.is_none() {
      self.tell("Page.navigate", json!({"url": "about:blank"}));
    }
    seen.stays();
    self.notes().note(format!(
      "After the last script the page wanted to go on to {}, which was stopped. Open it with `page.goto` if you want it.",
      Notes::short(wants.url.as_str())
    ));
  }

  fn paused(&self, params: &Value) {
    let held = Held {
      devtools: self.devtools.clone(),
      session: self.session.clone(),
      request: Some(params["requestId"].clone()),
    };
    let is_outermost = params["frameId"] == *self.target;
    if params.get("responseErrorReason").is_some() {
      return held.go_on();
    }
    if let Some(status) = params["responseStatusCode"].as_u64() {
      let status = u16::try_from(status).unwrap_or_default();
      let kind = file(params, status)
        .map(|file| file.media_type)
        .filter(|_| !(300..400).contains(&status));
      let is_shown = kind.as_deref().is_none_or(can_be_shown) && !is_to_save(params);
      if is_outermost {
        self.seen.send_modify(|seen| {
          seen.status = Some(status);
          if !is_shown {
            if !seen.told_to_leave {
              let url = Notes::short(&text(&params["request"], "url"));
              self.notes().note(format!(
                "The page led to a file and not to a page, {url}. Nothing is downloaded here."
              ));
            }
            seen.kind_of_file = Some(kind.unwrap_or_default());
            seen.stays();
          }
        });
      }
      if is_shown {
        held.go_on();
      }
      return;
    }
    if !is_outermost {
      return held.go_on();
    }
    let request = &params["request"];
    let url = text(request, "url") + request["urlFragment"].as_str().unwrap_or_default();
    let Ok(url) = Url::parse(&url) else { return };
    self.seen.send_modify(|seen| {
      if seen.site.as_ref().is_some_and(|site| site.holds(&url)) {
        seen.sets_out(url);
        return held.go_on();
      }
      seen.leaving = Some(Instant::now() + SETTLING);
      let posts = request["method"] != "GET";
      self.wants(
        seen,
        Wants {
          url,
          request: Some(held),
          posts,
        },
      );
    });
  }
}

/// The browser would open its own reader for a PDF, and save all others.
fn can_be_shown(kind: &str) -> bool {
  let (class, more) = kind.split_once('/').unwrap_or((kind, ""));
  let is_data = |ending: &str| more == ending || more.ends_with(&format!("+{ending}"));
  kind.is_empty() || ["text", "image"].contains(&class) || is_data("json") || is_data("xml") || is_data("javascript")
}

fn is_to_save(params: &Value) -> bool {
  let headers = params["responseHeaders"].as_array().into_iter().flatten();
  headers.into_iter().any(|header| {
    let is = |field: &str| header[field].as_str().unwrap_or_default().trim().to_ascii_lowercase();
    is("name") == "content-disposition" && is("value").starts_with("attachment")
  })
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn web_view_shows_what_a_browser_shows_in_a_page() {
    for shown in [
      "",
      "text/html",
      "text/plain",
      "application/json",
      "application/ld+json",
      "image/png",
      "image/svg+xml",
      "application/xhtml+xml",
    ] {
      assert!(can_be_shown(shown), "{shown}");
    }
    for other in [
      "application/pdf",
      "application/zip",
      "application/octet-stream",
      "video/mp4",
    ] {
      assert!(!can_be_shown(other), "{other}");
    }
  }
}
