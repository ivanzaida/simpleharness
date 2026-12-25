use std::collections::BTreeSet;
use std::sync::Arc;

use jiff::Timestamp;
use tokio::sync::{Mutex, watch};

use super::remembered;
use crate::store::{Store, StoreError};

const GOES_SINCE: &str = "goes_since";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stands {
  GoesSince(Timestamp),
  Still { stopped_by: BTreeSet<u64> },
}

pub struct Standstill {
  store: Arc<Store>,
  stands: watch::Sender<Stands>,
  saved: Mutex<Option<Timestamp>>,
}

impl Standstill {
  /// Only a window starts a runner, so there is somebody now.
  pub async fn open(store: Arc<Store>, now: Timestamp) -> Result<Self, StoreError> {
    let kept: Option<Option<i64>> = remembered::find(&store, GOES_SINCE).await?;
    let saved = match kept {
      Some(since) => since.map(|since| Timestamp::from_millisecond(since).unwrap_or(now)),
      None => Some(Timestamp::MIN),
    };
    let still = Self {
      store,
      stands: watch::Sender::new(Stands::GoesSince(saved.unwrap_or(now))),
      saved: Mutex::new(saved),
    };
    still.save().await;
    Ok(still)
  }

  pub fn goes_since(&self) -> Option<Timestamp> {
    match *self.stands.borrow() {
      Stands::GoesSince(since) => Some(since),
      Stands::Still { .. } => None,
    }
  }

  pub fn lasts(&self) -> bool {
    self.goes_since().is_none()
  }

  /// Nobody can end it before `does` is done. `false` if it is over already.
  pub fn while_it_lasts(&self, does: impl FnOnce()) -> bool {
    let stands = self.stands.borrow();
    let lasts = matches!(*stands, Stands::Still { .. });
    if lasts {
      does();
    }
    lasts
  }

  pub fn begins(&self, window: u64) {
    self.stands.send_modify(|stands| match stands {
      Stands::Still { stopped_by } => _ = stopped_by.insert(window),
      Stands::GoesSince(_) => {
        *stands = Stands::Still {
          stopped_by: [window].into(),
        }
      }
    });
  }

  pub fn ends(&self, now: Timestamp) {
    self.ends_if(now, |_| true);
  }

  /// A message can be on its way in a window that has just stopped everything, and is no sign that it stays.
  pub fn ends_for(&self, window: u64, now: Timestamp) {
    self.ends_if(now, |stopped_by| !stopped_by.contains(&window));
  }

  fn ends_if(&self, now: Timestamp, ends: impl FnOnce(&BTreeSet<u64>) -> bool) {
    self.stands.send_if_modified(|stands| {
      let ends = matches!(stands, Stands::Still { stopped_by } if ends(stopped_by));
      if ends {
        *stands = Stands::GoesSince(now);
      }
      ends
    });
  }

  pub fn follow(&self) -> watch::Receiver<Stands> {
    self.stands.subscribe()
  }

  pub async fn save(&self) {
    let mut saved = self.saved.lock().await;
    let now = self.goes_since();
    if *saved == now {
      return;
    }
    let since = now.map(Timestamp::as_millisecond);
    let json = since.map_or_else(|| "null".into(), |since| since.to_string());
    match remembered::keep(&self.store, GOES_SINCE, json).await {
      Ok(()) => *saved = now,
      Err(error) => tracing::error!(%error, "the next runner will not know since when messages go"),
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  const STOPS: u64 = 1;
  const OTHER: u64 = 2;

  #[tokio::test]
  async fn later_messages_go_only_since_somebody_is_there_again() {
    let folder = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&folder.path().join("a.db")).unwrap());
    let at = |second| Timestamp::from_second(second).unwrap();
    let opens = async |second| Standstill::open(store.clone(), at(second)).await.unwrap();

    let still = opens(100).await;
    still.ends(at(101));
    assert_eq!(still.goes_since(), Some(Timestamp::MIN), "nothing stood still");
    still.begins(STOPS);
    still.ends_for(STOPS, at(109));
    assert!(still.lasts());
    still.ends_for(OTHER, at(110));
    still.ends(at(111));
    assert_eq!(still.goes_since(), Some(at(110)));
    still.save().await;
    assert_eq!(opens(120).await.goes_since(), Some(at(110)));

    still.begins(STOPS);
    still.begins(OTHER);
    still.ends_for(STOPS, at(121));
    still.save().await;
    assert_eq!(opens(130).await.goes_since(), Some(at(130)));
    // After one that was killed as soon as it was there.
    assert_eq!(opens(140).await.goes_since(), Some(at(130)));
  }
}
