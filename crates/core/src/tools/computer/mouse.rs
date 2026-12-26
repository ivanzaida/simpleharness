use std::sync::Arc;
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::timeout;

const LONGEST_WAIT: Duration = Duration::from_secs(30);

/// One for all chats, for the person has only one. With it goes the keyboard.
#[derive(Default)]
pub struct Mouse {
  agent: watch::Sender<Option<String>>,
}

pub struct Held(Arc<Mouse>);

impl Drop for Held {
  fn drop(&mut self) {
    self.0.agent.send_replace(None);
  }
}

impl Mouse {
  pub async fn take(self: &Arc<Self>, agent: &str, waits_for: impl Fn(&str)) -> Result<Held, String> {
    self.take_within(LONGEST_WAIT, agent, waits_for).await
  }

  async fn take_within(
    self: &Arc<Self>,
    limit: Duration,
    agent: &str,
    waits_for: impl Fn(&str),
  ) -> Result<Held, String> {
    let mut has = self.agent.subscribe();
    let taking = async {
      loop {
        let other = has.borrow_and_update().clone();
        match other {
          None if self.is_taken_by(agent) => return Held(self.clone()),
          None => {}
          Some(other) => {
            waits_for(&other);
            // It cannot fail, for the sender is here.
            let _ = has.changed().await;
          }
        }
      }
    };
    let taken = timeout(limit, taking).await;
    taken.map_err(|_| {
      let other = self.agent.borrow().clone().unwrap_or_else(|| "Another agent".into());
      format!(
        "{other} has the mouse and the keyboard, and has not given them back for {} seconds. Only one agent can have them. Go \
         on with what needs neither, or try it again later.",
        limit.as_secs()
      )
    })
  }

  fn is_taken_by(&self, agent: &str) -> bool {
    self.agent.send_if_modified(|has| {
      let is_free = has.is_none();
      if is_free {
        *has = Some(agent.into());
      }
      is_free
    })
  }
}

#[cfg(test)]
mod tests {
  use std::sync::Mutex;

  use futures_util::FutureExt;
  use tokio::time::sleep;

  use super::*;

  const LONG: Duration = Duration::from_secs(60);
  const SHORT: Duration = Duration::from_millis(50);

  #[tokio::test]
  async fn computer_gives_the_mouse_to_one_agent_at_a_time() {
    let mouse = Arc::<Mouse>::default();
    let nobody = |other: &str| panic!("{other} has it");
    let first = mouse.take("Codex", nobody).await.unwrap();

    let waits_for = Mutex::new(Vec::new());
    let tells = |other: &str| waits_for.lock().unwrap().push(other.to_owned());
    let mut second = Box::pin(mouse.take_within(LONG, "DeepSeek", tells));
    assert!(second.as_mut().now_or_never().is_none());
    drop(first);
    let second = second.await.unwrap();
    assert_eq!(*waits_for.lock().unwrap(), ["Codex"]);

    let refused = mouse.take_within(SHORT, "Codex", |_| ()).await.err().unwrap();
    assert!(refused.starts_with("DeepSeek has the mouse"), "{refused}");
    drop(second);
    drop(mouse.take("Codex", nobody).await.unwrap());
  }

  #[tokio::test]
  async fn computer_never_gives_the_mouse_to_two() {
    let mouse = Arc::<Mouse>::default();
    let has_it = Arc::new(tokio::sync::Mutex::new(()));
    let all = (0..8).map(|number| {
      let (mouse, has_it) = (mouse.clone(), has_it.clone());
      tokio::spawn(async move {
        for _ in 0..20 {
          let held = mouse.take_within(LONG, &number.to_string(), |_| ()).await.unwrap();
          let alone = has_it.try_lock().unwrap();
          sleep(Duration::from_micros(100)).await;
          drop(alone);
          drop(held);
        }
      })
    });
    for one in futures_util::future::join_all(all).await {
      one.unwrap();
    }
  }
}
