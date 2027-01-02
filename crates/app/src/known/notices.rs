use std::sync::Arc;

use simpleharness_link::messages::{Ask, Reply};
use tokio_util::task::AbortOnDropHandle;

use crate::known::connection::{another, asking};
use crate::known::{KeptWith, Known};

/// Whatever was over while the two were not connected, or while the runner here was gone, is still shown here.
pub fn compares(known: &Known) -> Option<AbortOnDropHandle<()>> {
  let KeptWith::RunnerHere { here, computer } = &known.0.kept_with else {
    return None;
  };
  let (there, here, computer) = (Arc::downgrade(&known.0), Arc::downgrade(&here.0), computer.clone());
  let compares = async move {
    loop {
      let Some(runner_here) = here.upgrade().map(Known) else {
        return;
      };
      let next = another(&runner_here);
      let shown = asking(&runner_here, Ask::NoticesOf(computer.to_string()));
      drop(runner_here);
      if let Ok(Reply::Notices(shown)) = shown.await {
        let Some(known) = there.upgrade().map(Known) else {
          return;
        };
        // Also without any: so the other runner knows to whom to say that one is over.
        let over = asking(&known, Ask::NoticesOver(shown));
        drop(known);
        if let Ok(Reply::Notices(over)) = over.await
          && let Some(known) = there.upgrade().map(Known)
        {
          for notice in over {
            known.shows_notice(notice.chat, None, notice.mark);
          }
        }
      }
      next.await;
    }
  };
  Some(AbortOnDropHandle::new(known.0.runtime.spawn(compares)))
}
