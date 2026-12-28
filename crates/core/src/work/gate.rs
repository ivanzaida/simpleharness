use std::sync::Arc;

use tokio::sync::watch;

#[derive(Default)]
pub struct Stands {
  is_shut: bool,
  inside: usize,
}

/// Whoever is about to let an agent work goes through it. Once it is shut, nobody is on their way who could not be seen working.
#[derive(Clone, Default)]
pub struct Gate(Arc<watch::Sender<Stands>>);

/// To be held until the chat counts as working.
pub struct Pass(Gate);

/// Dropping it opens the gate.
pub struct Shut(Gate);

impl Gate {
  pub fn enters(&self) -> Option<Pass> {
    let mut is_in = false;
    self.0.send_if_modified(|stands| {
      is_in = !stands.is_shut;
      stands.inside += usize::from(is_in);
      false
    });
    is_in.then(|| Pass(self.clone()))
  }

  pub async fn enters_once_open(&self) -> Pass {
    let mut stands = self.0.subscribe();
    loop {
      if let Some(pass) = self.enters() {
        return pass;
      }
      // It lives as long as we do.
      let _ = stands.wait_for(|stands| !stands.is_shut).await;
    }
  }

  /// Nobody gets in while `is_idle` is asked.
  pub fn shuts_if(&self, is_idle: impl FnOnce() -> bool) -> Option<Shut> {
    let is_shut = self.0.send_if_modified(|stands| {
      let shuts = !stands.is_shut && stands.inside == 0 && is_idle();
      stands.is_shut |= shuts;
      shuts
    });
    is_shut.then(|| Shut(self.clone()))
  }

  pub fn follow(&self) -> watch::Receiver<Stands> {
    self.0.subscribe()
  }
}

impl Drop for Pass {
  fn drop(&mut self) {
    self.0.0.send_if_modified(|stands| {
      stands.inside -= 1;
      false
    });
  }
}

impl Drop for Shut {
  fn drop(&mut self) {
    self.0.0.send_modify(|stands| stands.is_shut = false);
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[tokio::test]
  async fn gate_shuts_only_behind_the_last_and_lets_all_in_once_it_opens() {
    let gate = Gate::default();
    let pass = gate.enters().unwrap();
    assert!(gate.shuts_if(|| true).is_none(), "somebody is on their way");
    drop(pass);
    assert!(gate.shuts_if(|| false).is_none());
    let shut = gate.shuts_if(|| true).unwrap();
    assert!(gate.enters().is_none() && gate.shuts_if(|| true).is_none());
    let waits = tokio::spawn({
      let gate = gate.clone();
      async move { drop(gate.enters_once_open().await) }
    });
    tokio::task::yield_now().await;
    assert!(!waits.is_finished());
    drop(shut);
    waits.await.unwrap();
    assert!(gate.shuts_if(|| true).is_some());
  }
}
