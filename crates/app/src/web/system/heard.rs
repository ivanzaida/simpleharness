use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use lurq::core::Signal;
use lurq_browser::{End, What};
use serde_json::Value;
use simpleharness_ui::signals::set;

use crate::web::{Missing, Stands};

/// What a page is told to have done and has done. WebView2 says why one did not come, but `lurq_browser` only through its
/// journal, which tells of the frames in a page in the same way.
pub struct Heard {
  pub address: Signal<String>,
  pub loads: Signal<bool>,
  pub stands: Signal<Stands>,
  going: Mutex<String>,
  is_quiet: AtomicBool,
}

impl Heard {
  pub fn going_to(address: &str) -> Self {
    let address = if address == "about:blank" { "" } else { address };
    Self {
      address: Signal::new(address.to_owned()),
      loads: Signal::new(true),
      stands: Signal::new(Stands::Shown),
      going: Mutex::default(),
      is_quiet: AtomicBool::new(false),
    }
  }

  pub fn goes_to(&self, address: &str) {
    *self.going.lock().unwrap_or_else(PoisonError::into_inner) = address.to_owned();
  }

  /// By a person. Until something is there, what failed before is covered, for behind it is the browser's own page.
  pub fn is_sent(&self, address: Option<&str>) {
    self.is_quiet.store(false, Ordering::Relaxed);
    if let Some(address) = address {
      set(&self.address, address.to_owned());
    }
    if let Stands::Missing(missing) = self.stands.get_untracked() {
      set(&self.stands, Stands::Covered(missing));
    }
  }

  /// Not while it is still trying.
  pub fn is_sent_quietly(&self) -> bool {
    let is_missing = self
      .stands
      .with_untracked(|stands| matches!(stands, Stands::Missing(_)));
    is_missing && !self.is_quiet.swap(true, Ordering::Relaxed)
  }

  pub fn missing_address(&self) -> Option<String> {
    let is_shown = self.stands.with_untracked(|stands| *stands == Stands::Shown);
    (!is_shown).then(|| self.address.get_untracked())
  }

  pub fn is_at(&self, address: &str) {
    if address.starts_with("http://") || address.starts_with("https://") {
      set(&self.address, address.to_owned());
    }
  }

  pub fn loads_now(&self, loads: bool) {
    if loads {
      set(&self.loads, !self.is_quiet.load(Ordering::Relaxed));
      return;
    }
    self.is_quiet.store(false, Ordering::Relaxed);
    set(&self.loads, false);
    // Stopped, or it was a file.
    if let Stands::Covered(missing) = self.stands.get_untracked() {
      set(&self.stands, Stands::Missing(missing));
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
    let going = self.going.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let is_the_page = kind == "Document" && without_place(address) == without_place(&going);
    if let Some(missing) = missing(why).filter(|_| is_the_page) {
      set(&self.stands, Stands::Missing(missing));
    }
  }

  pub fn arrives(&self, said: &Value) {
    let frame = &said["frame"];
    if frame["parentId"].is_string() {
      return;
    }
    let is_missing = self
      .stands
      .with_untracked(|stands| matches!(stands, Stands::Missing(_)));
    match frame["unreachableUrl"].is_string() {
      // Such as an answer without a page, which is no failure of the way there.
      true if !is_missing => set(&self.stands, Stands::Missing(Missing::Other)),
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
