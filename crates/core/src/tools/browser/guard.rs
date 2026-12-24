use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use futures_util::future::BoxFuture;
use url::Url;

use crate::browser::{Clock, Host};
use crate::tools::approval::Need;
use crate::tools::door::Asks;
use crate::tools::path::Place;

/// What the person has said once is not asked again in the same script.
pub struct Guard {
  asks: Asks,
  script: String,
  clock: Clock,
  said: Mutex<HashMap<(String, bool), Result<(), String>>>,
}

impl Guard {
  pub fn new(asks: Asks, script: String) -> Self {
    Self {
      asks,
      script,
      clock: Clock::start(),
      said: Mutex::default(),
    }
  }

  /// By the rules of `read_file`, for the page gets what is in it.
  pub async fn may_give(&self, path: &str) -> Result<Place, String> {
    let place = self.asks.workspace().find(path)?;
    let shown = place.shown.clone();
    match place.full.metadata() {
      Ok(file) if file.is_file() => {}
      Ok(_) => return Err(format!("`{shown}` is a folder. Give the files in it one by one.")),
      // Outside the workspace it is not told, for nobody has allowed a look there.
      Err(_) if !place.outside => return Err(format!("There is no file `{shown}`. Look for it with `list_files`.")),
      Err(_) => {}
    }
    let _stopped = self.clock.stop();
    self.asks.allow(Need::Read(place.clone())).await?;
    match place.full.is_file() {
      true => Ok(place),
      false => Err(format!("There is no file `{shown}`.")),
    }
  }
}

impl Host for Guard {
  fn may_open<'a>(&'a self, url: &'a Url, own: bool) -> BoxFuture<'a, Result<(), String>> {
    Box::pin(async move {
      let site = (url.origin().ascii_serialization(), own);
      let said = || self.said.lock().unwrap_or_else(PoisonError::into_inner);
      if let Some(said) = said().get(&site) {
        return said.clone();
      }
      let need = Need::Open {
        url: url.clone(),
        script: self.script.clone(),
        own,
      };
      let answer = {
        let _stopped = self.clock.stop();
        self.asks.allow(need).await
      };
      said().insert(site, answer.clone());
      answer
    })
  }

  fn clock(&self) -> &Clock {
    &self.clock
  }
}
