use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use lurq::core::Signal;
use lurq_browser::{End, What};
use serde_json::Value;
use simpleharness_ui::signals::set;
use url::Url;

use crate::known::lock;
use crate::web::agent::hands::Hands;
use crate::web::agent::trace::site_of;
use crate::web::agent::words;
use crate::web::{Missing, Stands};

/// WebView2 says why a page did not come, but `lurq_browser` only through its journal, which tells of the frames in a page in the
/// same way.
pub struct Heard {
  pub address: Signal<String>,
  pub loads: Signal<bool>,
  pub stands: Signal<Stands>,
  way: Mutex<Way>,
  going: Mutex<String>,
  has_come_to: Mutex<String>,
  is_quiet: AtomicBool,
  has_not_begun: AtomicBool,
  asks_who_it_is: AtomicUsize,
  hands: Arc<Hands>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Way {
  To(String),
  ThroughHistory,
  #[default]
  Again,
}

impl Heard {
  pub fn going_to(address: &str, hands: &Arc<Hands>) -> Self {
    Self {
      address: Signal::new(address.to_owned()),
      loads: Signal::new(true),
      stands: Signal::new(Stands::Shown),
      way: Mutex::default(),
      going: Mutex::default(),
      has_come_to: Mutex::default(),
      is_quiet: AtomicBool::new(false),
      has_not_begun: AtomicBool::new(true),
      asks_who_it_is: AtomicUsize::new(0),
      hands: hands.clone(),
    }
  }

  pub fn hands(&self) -> &Arc<Hands> {
    &self.hands
  }

  pub fn goes_to(&self, address: &str) {
    self.has_not_begun.store(false, Ordering::Relaxed);
    address.clone_into(&mut lock(&self.going));
  }

  /// By a person. Until something is there, what failed before is covered, for behind it is the browser's own page.
  pub fn is_sent(&self, way: Way) {
    self.is_quiet.store(false, Ordering::Relaxed);
    self.has_not_begun.store(true, Ordering::Relaxed);
    if let Way::To(address) = &way {
      set(&self.address, address.clone());
    }
    *lock(&self.way) = way;
    self.covers();
  }

  pub fn stays_after_all(&self) {
    self.has_not_begun.store(false, Ordering::Relaxed);
    self.is_where_it_was();
  }

  /// lurq_browser draws nothing of its own over a page that it does not draw.
  pub fn is_stuck(&self, is_stuck: bool) {
    let now = self.stands.get_untracked();
    match (is_stuck, now) {
      (true, Stands::Shown) => set(&self.stands, Stands::Stuck),
      (false, Stands::Stuck) => set(&self.stands, Stands::Shown),
      _ => {}
    }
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
    self.asks_who_it_is.fetch_add(1, Ordering::Relaxed);
    self.covers();
  }

  pub fn is_told_who_it_is(&self) {
    self.asks_who_it_is.fetch_sub(1, Ordering::Relaxed);
  }

  fn still_asks_who_it_is(&self) -> bool {
    self.asks_who_it_is.load(Ordering::Relaxed) > 0
  }

  fn uncovers(&self) {
    if let Stands::Covered(missing) = self.stands.get_untracked() {
      set(&self.stands, Stands::Missing(missing));
    }
  }

  fn fails(&self, why: Missing, going: Option<&str>) {
    let is_sent_elsewhere = self.has_not_begun.load(Ordering::Relaxed);
    if let Some(going) = going.filter(|_| !is_sent_elsewhere) {
      set(&self.address, going.to_owned());
    }
    let stands = match self.still_asks_who_it_is() {
      true => Stands::Covered(why),
      false => Stands::Missing(why),
    };
    set(&self.stands, stands);
    let site = self.address.with_untracked(|address| site_of(address));
    self.hands.complains(&words::missing(why, &site.unwrap_or_default()));
  }

  pub fn has_no_browser(&self) {
    set(&self.stands, Stands::Missing(Missing::NoBrowser));
  }

  pub fn missing_address(&self) -> Option<String> {
    let is_there = |stands: &Stands| matches!(stands, Stands::Shown | Stands::Stuck);
    let is_there = self.stands.with_untracked(is_there);
    (!is_there).then(|| self.address.get_untracked())
  }

  pub fn is_at(&self, address: &str) {
    if address.starts_with("http://") || address.starts_with("https://") {
      address.clone_into(&mut lock(&self.has_come_to));
      set(&self.address, address.to_owned());
      self.hands.is_at(address);
    }
  }

  /// It was stopped or refused, or it was a file, unless it has come.
  fn is_where_it_was(&self) {
    self.uncovers();
    let has_come_to = lock(&self.has_come_to).clone();
    let goes_somewhere = self.address.with_untracked(|address| !address.is_empty());
    match has_come_to.is_empty() {
      false => {
        self.hands.is_at(&has_come_to);
        set(&self.address, has_come_to);
      }
      true if goes_somewhere => self.fails(Missing::Other, None),
      true => {}
    }
  }

  /// Says whether it has come to where it was sent, or stays where it is.
  pub fn loads_now(&self, loads: bool) -> bool {
    if loads {
      // Where nobody has sent it, the browser or we look by ourselves whether it comes.
      set(&self.loads, !self.is_missing());
      return false;
    }
    self.is_quiet.store(false, Ordering::Relaxed);
    set(&self.loads, false);
    // What ended just before somebody has sent it on says nothing of where it goes now.
    let has_ended = !self.has_not_begun.load(Ordering::Relaxed) && !self.still_asks_who_it_is();
    if has_ended {
      self.is_where_it_was();
    }
    has_ended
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
      self.fails(missing, Some(&going));
    }
  }

  /// Of a move within the page or in a frame the browser never says that it loads. A page moves by itself as well, also while it is
  /// on its way to another one.
  pub fn has_moved_there(&self, said: &Value) -> bool {
    match &*lock(&self.way) {
      Way::To(address) => {
        let at = said["url"].as_str().map(Url::parse);
        at.is_some_and(|at| at.is_ok_and(|at| at.as_str() == address))
      }
      Way::ThroughHistory => true,
      Way::Again => false,
    }
  }

  /// Says whether it is another page, and not a frame in it.
  pub fn arrives(&self, said: &Value) -> bool {
    let frame = &said["frame"];
    if frame["parentId"].is_string() {
      return false;
    }
    match frame["unreachableUrl"].as_str() {
      // Such as an answer without a page, which is no failure of the way there.
      Some(going) if !self.is_missing() => self.fails(Missing::Other, Some(going)),
      Some(_) => {}
      None => {
        // The page that has opened this one can write there, and no address of another may stand above that.
        if frame["url"] == "about:blank" {
          lock(&self.has_come_to).clear();
          set(&self.address, String::new());
        }
        set(&self.stands, Stands::Shown);
      }
    }
    true
  }
}

pub fn without_place(address: &str) -> &str {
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
