use std::sync::Weak;
use std::time::Duration;

use simpleharness_link::chat::Begun;
use simpleharness_link::messages::{Refusal, With};
use simpleharness_link::told;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;

use super::refusal::{of_chat, refused};
use super::{Room, begun};
use crate::agent::{AgentError, UsedUpModel};
use crate::conversation::{Answerer, Reason};
use crate::event::FailureKind;

const GATHERS_FOR: Duration = Duration::from_secs(1);

#[cfg(feature = "testing")]
#[derive(Default)]
pub struct Gathering {
  armed: std::sync::atomic::AtomicBool,
  entered: tokio::sync::Notify,
  released: tokio::sync::Notify,
}

#[cfg(feature = "testing")]
impl Gathering {
  pub fn new() -> Arc<Self> {
    Arc::new(Self::default())
  }

  pub fn arm(&self) {
    self.armed.store(true, std::sync::atomic::Ordering::SeqCst);
  }

  fn is_armed(&self) -> bool {
    self.armed.load(std::sync::atomic::Ordering::SeqCst)
  }

  pub async fn entered(&self) {
    self.entered.notified().await;
  }

  pub fn lets_go(&self) {
    self.released.notify_one();
  }

  async fn holds(&self) {
    self.entered.notify_one();
    self.released.notified().await;
  }
}

#[cfg(feature = "testing")]
use std::sync::Arc;

impl Room {
  /// Before anything is locked, for the person can say something in the meantime, and then that goes first.
  pub(super) async fn gathers(&self, given_up: &CancellationToken) {
    if self.chat.next_to_send().is_none() && self.chat.next_to_wake().is_some() {
      #[cfg(feature = "testing")]
      if let Some(gathering) = self.gathering.get().filter(|gathering| gathering.is_armed()) {
        let _ = given_up.run_until_cancelled(gathering.holds()).await;
        return;
      }
      let _ = given_up.run_until_cancelled(sleep(GATHERS_FOR)).await;
    }
  }

  pub(super) async fn wake_next(&self, given_up: &CancellationToken) -> Result<(), Refusal> {
    while let Some(by) = self.chat.next_to_wake() {
      let ready = async {
        let ready = self.ready(&with(&by), given_up).await?;
        // Only now, for an account that says that it has money again is no longer at its limit.
        self.has_room_for(&by).map(|()| ready)
      };
      // Why it cannot be told stands in the chat.
      if self
        .wake(&by, ready, Reason::Task, given_up)
        .await
        .is_ok_and(|works| works)
      {
        break;
      }
      if given_up.is_cancelled() {
        break;
      }
    }
    Ok(())
  }

  pub async fn tell_now(
    &self,
    untold: u64,
    with_other: Option<&With>,
    given_up: &CancellationToken,
  ) -> Result<(), Refusal> {
    let _one_at_a_time = self.beginning.lock().await;
    let other = with_other.map(|with| begun(&self.kit.settings(), with)).transpose()?;
    if let Some(by) = self.chat.wants_told(untold, other).map_err(of_chat)? {
      let with = with(&by);
      let ready = self.ready(&with, given_up);
      self.wake(&by, ready, Reason::Person, given_up).await?;
    }
    Ok(())
  }

  async fn wake(
    &self,
    by: &Begun,
    ready: impl Future<Output = Result<Answerer, Refusal>>,
    reason: Reason,
    given_up: &CancellationToken,
  ) -> Result<bool, Refusal> {
    let Some(ready) = given_up.run_until_cancelled(ready).await else {
      self.chat.hold_back();
      return Err(refused(told!("chat.message_stopped")));
    };
    let ready = match ready {
      Ok(answerer) => self.wants_plan_as_before().await.map(|()| answerer).map_err(of_chat),
      refused => refused,
    };
    let woken = match ready {
      Ok(answerer) => self.chat.wake(by, answerer, reason).await.map_err(of_chat),
      Err(why) => Err(why),
    };
    if let Err(why) = &woken {
      self.chat.cannot_wake(by, why);
      if let Some(rooms) = self.kit.parts().rooms.get().and_then(Weak::upgrade)
        && let Err(error) = rooms.gives_mail_back(self.chat.id(), &why.told).await
      {
        tracing::warn!(
          why = error.told.sentence,
          "what another chat has written stays with a chat that cannot begin"
        );
      }
    }
    woken
  }

  /// Only for a turn that begins by itself: a person may know better than we that the limit is over.
  pub(super) fn has_room_for(&self, by: &Begun) -> Result<(), Refusal> {
    let Some(limit) = self.kit.limit_of(by) else {
      return Ok(());
    };
    let model = limit.model.map(|name| UsedUpModel { name, ran_as: None });
    let agent = by.agent.clone();
    let error = AgentError::AtLimit {
      agent,
      model,
      until: None,
    };
    Err(Refusal {
      kind: FailureKind::AtLimit { until: limit.until },
      told: error.told().whole(),
    })
  }
}

pub(super) fn with(by: &Begun) -> With {
  With {
    account: by.account.clone(),
    model: by.model.clone(),
    effort: by.effort.clone(),
  }
}
