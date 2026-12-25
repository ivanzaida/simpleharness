use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use lurq::core::Signal;
use lurq_browser::{End, What};
use serde_json::Value;
use simpleharness_ui::signals::set;

use crate::known::lock;
use crate::web::{Missing, Stands};

/// What a page is told to have done and has done. WebView2 says why one did not come, but `lurq_browser` only through its
/// journal, which tells of the frames in a page in the same way.
pub struct Heard {
  pub address: Signal<String>,
  pub loads: Signal<bool>,
  pub stands: Signal<Stands>,
  /// Where it was to go last, which can fail.
  going: Mutex<String>,
  /// Where it has come to.
  at: Mutex<String>,
  is_quiet: AtomicBool,
  has_not_begun: AtomicBool,
  asks_who_it_is: AtomicBool,
}

impl Heard {
  pub fn going_to(address: &str) -> Self {
    let address = if address == "about:blank" { "" } else { address };
    Self {
      address: Signal::new(address.to_owned()),
      loads: Signal::new(true),
      stands: Signal::new(Stands::Shown),
      going: Mutex::default(),
      at: Mutex::default(),
      is_quiet: AtomicBool::new(false),
      has_not_begun: AtomicBool::new(true),
      asks_who_it_is: AtomicBool::new(false),
    }
  }

  pub fn goes_to(&self, address: &str) {
    address.clone_into(&mut lock(&self.going));
  }

  /// By a person. Until something is there, what failed before is covered, for behind it is the browser's own page.
  pub fn is_sent(&self, address: Option<&str>) {
    self.is_quiet.store(false, Ordering::Relaxed);
    self.has_not_begun.store(true, Ordering::Relaxed);
    if let Some(address) = address {
      set(&self.address, address.to_owned());
    }
    self.covers();
  }

  fn covers(&self) {
    if let Stands::Missing(missing) = self.stands.get_untracked() {
      set(&self.stands, Stands::Covered(missing));
    }
  }

  /// Not while it is still trying.
  pub fn is_sent_quietly(&self) -> bool {
    self.is_missing() && !self.is_quiet.swap(true, Ordering::Relaxed)
  }

  fn is_missing(&self) -> bool {
    self
      .stands
      .with_untracked(|stands| matches!(stands, Stands::Missing(_)))
  }

  /// WebView2 has a page that asks for it fail at once, and loads it again whatever the answer is.
  pub fn asks_who_it_is(&self) {
    self.asks_who_it_is.store(true, Ordering::Relaxed);
    self.covers();
  }

  pub fn is_told_who_it_is(&self) {
    self.asks_who_it_is.store(false, Ordering::Relaxed);
  }

  fn uncovers(&self) {
    if let Stands::Covered(missing) = self.stands.get_untracked() {
      set(&self.stands, Stands::Missing(missing));
    }
  }

  fn fails(&self, why: Missing) {
    let stands = match self.asks_who_it_is.load(Ordering::Relaxed) {
      true => Stands::Covered(why),
      false => Stands::Missing(why),
    };
    set(&self.stands, stands);
  }

  pub fn missing_address(&self) -> Option<String> {
    let is_shown = self.stands.with_untracked(|stands| *stands == Stands::Shown);
    (!is_shown).then(|| self.address.get_untracked())
  }

  pub fn is_at(&self, address: &str) {
    if address.starts_with("http://") || address.starts_with("https://") {
      address.clone_into(&mut lock(&self.at));
      set(&self.address, address.to_owned());
    }
  }

  /// It was stopped or refused, or it was a file, unless it has come.
  fn is_where_it_was(&self) {
    self.uncovers();
    let at = lock(&self.at).clone();
    let goes_somewhere = self.address.with_untracked(|address| !address.is_empty());
    match at.is_empty() {
      false => set(&self.address, at),
      true if goes_somewhere => self.fails(Missing::Other),
      true => {}
    }
  }

  pub fn loads_now(&self, loads: bool) {
    if loads {
      self.has_not_begun.store(false, Ordering::Relaxed);
      // Where nobody has sent it, the browser or we look by ourselves whether it comes.
      set(&self.loads, !self.is_missing());
      return;
    }
    self.is_quiet.store(false, Ordering::Relaxed);
    set(&self.loads, false);
    // What ended just before somebody has sent it on says nothing of where it goes now.
    if !self.has_not_begun.load(Ordering::Relaxed) && !self.asks_who_it_is.load(Ordering::Relaxed) {
      self.is_where_it_was();
    }
  }

  pub fn has_failed(&self, what: &What) {
    let What::Request {
      address,
      kind,
      end: End::Failed(why),
      ..
    } = what
    else {
      return;
    };
    let going = lock(&self.going).clone();
    let is_the_page = kind == "Document" && without_place(address) == without_place(&going);
    if let Some(missing) = missing(why).filter(|_| is_the_page) {
      self.fails(missing);
    }
  }

  pub fn arrives(&self, said: &Value) {
    let frame = &said["frame"];
    if frame["parentId"].is_string() {
      return;
    }
    match frame["unreachableUrl"].is_string() {
      // Such as an answer without a page, which is no failure of the way there.
      true if !self.is_missing() => self.fails(Missing::Other),
      true => {}
      false => set(&self.stands, Stands::Shown),
    }
  }
}

fn without_place(address: &str) -> &str {
  address.split('#').next().unwrap_or_default()
}

/// `None` where the page before stays: it was stopped, or a file is saved.
fn missing(why: &str) -> Option<Missing> {
  let why = why.strip_prefix("net::ERR_").unwrap_or(why);
  let missing = match why {
    "ABORTED" => return None,
    "INTERNET_DISCONNECTED" | "NETWORK_CHANGED" => Missing::NoInternet,
    "NAME_NOT_RESOLVED" => Missing::NoSuchSite,
    "EMPTY_RESPONSE" | "TIMED_OUT" | "ADDRESS_UNREACHABLE" | "SOCKET_NOT_CONNECTED" => Missing::NoAnswer,
    why if why.starts_with("CONNECTION_") => Missing::NoAnswer,
    _ => Missing::Other,
  };
  Some(missing)
}
