//! The runner's list of the accounts at their limit, for one agent and without the rest of the runner.

use std::sync::Arc;
use std::time::Duration;

use simpleharness_core::agent::{Agent, Turn, start};
use simpleharness_core::event::{End, Event};
use simpleharness_core::settings::SettingsStore;
use simpleharness_core::store::Store;
use simpleharness_core::work::limits::Limits;
use tokio::runtime::Runtime;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use super::keys::MemoryKeys;

pub struct Listed(Limits);

/// Runs a test with a new list. Its folder goes last, when nobody works in it any more.
pub fn listed(test: impl AsyncFnOnce(&Listed)) {
  let folder = tempfile::tempdir().unwrap();
  let runtime = Runtime::new().unwrap();
  runtime.block_on(async {
    let store = Arc::new(Store::open(&folder.path().join("a.db")).unwrap());
    let keys = Arc::new(MemoryKeys::default());
    let settings = SettingsStore::open(store.clone(), keys, folder.path());
    let settings = Arc::new(settings.await.unwrap());
    let limits = Limits::open(store, settings).await.unwrap();
    test(&Listed(limits)).await;
  });
}

impl Listed {
  /// How a turn with this account ended, and which of its models are used up now. `None` stands for all of them.
  pub async fn after(&self, account: &str, agent: impl Agent, turn: Turn) -> (End, Vec<Option<String>>) {
    let agent = self.0.watched(account, Arc::new(agent));
    let mut events = start(agent, turn, CancellationToken::new());
    let end = loop {
      let event = timeout(Duration::from_secs(60), events.recv());
      if let Event::End(end) = event.await.expect("an event in time").expect("an end") {
        break end;
      }
    };
    let limits = self.0.follow().borrow().clone();
    let of_it = limits.into_iter().filter(|limit| limit.account == account);
    (end, of_it.map(|limit| limit.model).collect())
  }
}
