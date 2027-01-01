use serde::{Deserialize, Serialize};
use serde_json::Value;
use simpleharness_link::chat::ChatId;

use super::board::Subject;
use crate::store::{Store, StoreError};
use crate::work::remembered;

const NAME: &str = "notices that stay";

/// What needs the person, for a runner that crashes cannot take it away.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Kept {
  pub own: Vec<Own>,
  #[serde(default)]
  pub of_others: Vec<OfAnother>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Own {
  pub chat: ChatId,
  pub mark: u64,
  pub is_elsewhere: bool,
  /// A [`Subject`]. Another version can have others, and one that cannot be read must not hide the rest.
  stop: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OfAnother {
  pub computer: String,
  pub chat: ChatId,
  pub mark: u64,
}

impl Own {
  pub fn new(chat: ChatId, mark: u64, is_elsewhere: bool, what: &Subject) -> Self {
    let stop = match what {
      // No question outlives its runner.
      Subject::Asks { .. } => None,
      stop => serde_json::to_value(stop).ok(),
    };
    Self {
      chat,
      mark,
      is_elsewhere,
      stop,
    }
  }

  pub fn stop(&self) -> Option<Subject> {
    serde_json::from_value(self.stop.clone()?).ok()
  }
}

impl Kept {
  pub async fn read(store: &Store) -> Self {
    let kept = remembered::find(store, NAME).await;
    let kept =
      kept.inspect_err(|error| tracing::warn!(%error, "nobody knows which notices an earlier runner has left"));
    kept.ok().flatten().unwrap_or_default()
  }

  pub async fn save(&self, store: &Store) -> Result<(), StoreError> {
    let json = serde_json::to_string(self).unwrap_or_default();
    remembered::keep(store, NAME, json).await
  }
}
