use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, PoisonError};

use futures_util::future::BoxFuture;
use tokio::task::spawn_blocking;
use url::Url;

use super::pages::Hosts;
use crate::browser::{Clock, Host};
use crate::question::Who;
use crate::tools::approval::Need;
use crate::tools::door::Asks;
use crate::tools::path::Place;

/// What the person has said once is not asked again in the same script.
pub struct Guard {
  asks: Asks,
  script: String,
  clock: Clock,
  said: Mutex<HashMap<(String, bool), Result<(), String>>>,
  given: FilesWithKeys,
  in_small_letters: String,
  named: Hosts,
}

pub type FilesWithKeys = Arc<Mutex<BTreeSet<String>>>;

impl Guard {
  pub fn new(asks: Asks, script: String, given: FilesWithKeys, named: Hosts) -> Self {
    // Whatever the pages show may have come from there.
    asks.may_show(given.lock().unwrap_or_else(PoisonError::into_inner).iter().cloned());
    Self {
      asks,
      in_small_letters: script.to_lowercase(),
      script,
      clock: Clock::start(),
      said: Mutex::default(),
      given,
      named,
    }
  }

  pub fn who(&self) -> &Who {
    self.asks.who()
  }

  /// A script can also open an address that it has read in a page, so what counts is that the host stands in its code. The
  /// next script need not have it in there.
  pub fn remember_if_named(&self, url: &Url) {
    if let Some(host) = url.host_str().filter(|host| self.in_small_letters.contains(host)) {
      let mut named = self.named.lock().unwrap_or_else(PoisonError::into_inner);
      named.insert(host.to_owned());
    }
  }

  /// By the rules of `read_file`, for the page gets what is in it.
  pub async fn may_give(&self, path: &str) -> Result<Place, String> {
    let (asks, path) = (self.asks.clone(), path.to_owned());
    let place = spawn_blocking(move || {
      let place = asks.workspace().find(&path)?;
      let shown = &place.shown;
      match place.full.metadata() {
        Ok(file) if file.is_file() => Ok(place),
        // Outside the workspace nobody has allowed a look yet, so it is not told what is there.
        _ if place.outside => Ok(place),
        Ok(_) => Err(is_folder(shown)),
        Err(_) => Err(format!("There is no file `{shown}`. Look for it with `list_files`.")),
      }
    });
    let place = place.await.map_err(|error| error.to_string())??;
    {
      let _stopped = self.clock.stop();
      self.asks.allow(Need::Read(place.clone())).await?;
    }
    let given = self.given.clone();
    let place = spawn_blocking(move || {
      let shown = &place.shown;
      match place.full.metadata() {
        Ok(file) if file.is_file() => {}
        Ok(_) => return Err(is_folder(shown)),
        Err(_) => return Err(format!("There is no file `{shown}`.")),
      }
      if place.holds_keys() {
        let mut given = given.lock().unwrap_or_else(PoisonError::into_inner);
        given.insert(shown.clone());
      }
      Ok(place)
    });
    place.await.map_err(|error| error.to_string())?
  }
}

impl Host for Guard {
  fn may_open<'a>(&'a self, url: &'a Url, within_this_computer: bool) -> BoxFuture<'a, Result<(), String>> {
    Box::pin(async move {
      let site = (url.origin().ascii_serialization(), within_this_computer);
      let said = || self.said.lock().unwrap_or_else(PoisonError::into_inner);
      if let Some(said) = said().get(&site) {
        return said.clone();
      }
      let need = Need::Open {
        url: url.clone(),
        script: self.script.clone(),
        within_this_computer,
      };
      let answer = {
        let _stopped = self.clock.stop();
        self.asks.allow(need).await
      };
      said().insert(site, answer.clone());
      answer
    })
  }

  fn has_named(&self, url: &Url) -> bool {
    self.remember_if_named(url);
    let named = self.named.lock().unwrap_or_else(PoisonError::into_inner);
    url.host_str().is_some_and(|host| named.contains(host))
  }

  fn clock(&self) -> &Clock {
    &self.clock
  }
}

fn is_folder(shown: &str) -> String {
  format!("`{shown}` is a folder. Give the files in it one by one.")
}
