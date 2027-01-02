use std::sync::Arc;

use lurq::core::Effect;
use lurq_browser::{Error, JournalOptions, Site, WebPage};
use serde_json::{Value, json};
use simpleharness_link::settings::Theme;

use super::{Came, Hears};
use crate::web::Missing;

pub fn journal() -> JournalOptions {
  JournalOptions {
    network: true,
    ..JournalOptions::default()
  }
}

pub struct Arrivals;

pub type Listens = Effect;

impl Arrivals {
  pub fn new() -> Self {
    Self
  }

  pub fn scripts(&self) -> Vec<String> {
    Vec::new()
  }

  pub fn goes_to(&self, _address: &str) {}

  pub fn has_ended(&self) {}

  pub fn listen(&self, page: &WebPage, hears: Hears) -> Listens {
    let hears = Arc::new(hears);
    page.on_cdp("Page.frameNavigated", {
      let hears = hears.clone();
      move |said| match came(&said) {
        Some(came) => (hears.comes)(came),
        None => (hears.moves)(address(&said)),
      }
    });
    page.on_cdp("Page.navigatedWithinDocument", {
      let hears = hears.clone();
      move |said| (hears.moves)(address(&said))
    });
    let address = page.address().clone();
    Effect::new(move || (hears.is_at)(&address.get()))
  }
}

fn address(said: &Value) -> &str {
  said["url"].as_str().unwrap_or_default()
}

fn came(said: &Value) -> Option<Came> {
  let frame = &said["frame"];
  if frame["parentId"].is_string() {
    return None;
  }
  Some(match frame["unreachableUrl"].as_str() {
    Some(going) => Came::Why {
      going: going.to_owned(),
    },
    None => Came::Page {
      address: address(frame).to_owned(),
    },
  })
}

pub fn tell_the_theme(page: &WebPage, theme: Theme) {
  let value = match theme {
    Theme::Dark => "dark",
    Theme::Light => "light",
  };
  let features = json!([{ "name": "prefers-color-scheme", "value": value }]);
  drop(page.cdp("Emulation.setEmulatedMedia", json!({ "features": features })));
}

pub fn may_send_a_form_unasked(_address: &str) -> bool {
  false
}

/// A browser that does not start for the same reason as before is still in the life that it was in.
pub fn may_not_start(page: &WebPage, tells: impl FnOnce() + Send + 'static) {
  page.cdp("Page.getNavigationHistory", json!({})).then(move |said| {
    if matches!(said, Err(Error::NoBrowser(_))) {
      tells();
    }
  });
}

/// Of each step it is told already.
pub fn after_a_step_through_history(_page: &WebPage, _tells: impl FnOnce() + Send + 'static) {}

/// All but its cookies and what is the page's alone.
pub async fn forget_site(page: &WebPage, site: &Site) {
  let of_site = json!({ "origin": site.as_str(), "storageTypes": "all" });
  let _ = page.cdp("Storage.clearDataForOrigin", of_site).await;
}

/// `None` where the page before stays: it was stopped, or a file is saved.
pub fn missing(why: &str) -> Option<Missing> {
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
