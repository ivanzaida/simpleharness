use std::sync::Arc;
use std::time::Duration;

use lurq::core::Signal;
use simpleharness_link::messages::{Ask, Refusal};
use simpleharness_link::settings::{Change, Settings};
use simpleharness_ui::signals::{Truth, set, until};

use crate::desk::Desk;

const UNTIL_THE_NEWS: Duration = Duration::from_secs(1);

type Kept<T> = dyn Fn(&Settings) -> Option<T> + Send + Sync;

#[derive(Clone)]
pub struct Latest<T> {
  desk: Desk,
  stand: Signal<Stand<T>>,
  truth: Arc<Truth<Stand<T>, Stand<T>>>,
  change: Arc<dyn Fn(T) -> Change + Send + Sync>,
  kept: Arc<Kept<T>>,
  then: Arc<dyn Fn() + Send + Sync>,
}

#[derive(Clone, PartialEq)]
struct Stand<T> {
  on_its_way: Option<T>,
  waiting: Option<T>,
  refused: Option<Refusal>,
}

impl<T: Clone + PartialEq + Send + Sync + 'static> Latest<T> {
  pub fn new(
    desk: &Desk,
    change: impl Fn(T) -> Change + Send + Sync + 'static,
    kept: impl Fn(&Settings) -> Option<T> + Send + Sync + 'static,
  ) -> Self {
    let idle = Stand {
      on_its_way: None,
      waiting: None,
      refused: None,
    };
    let stand = Signal::new(idle.clone());
    let show = {
      let stand = stand.clone();
      move |now| set(&stand, now)
    };
    Self {
      desk: desk.clone(),
      stand,
      truth: Arc::new(Truth::new(idle, Stand::clone, show)),
      change: Arc::new(change),
      kept: Arc::new(kept),
      then: Arc::new(|| {}),
    }
  }

  /// `then` runs only once nothing waits any more.
  pub fn then(self, then: impl Fn() + Send + Sync + 'static) -> Self {
    Self {
      then: Arc::new(then),
      ..self
    }
  }

  /// `None` once the settings have it.
  pub fn chosen(&self) -> Option<T> {
    let stand = self.stand.get();
    stand.waiting.or(stand.on_its_way)
  }

  pub fn is_on_its_way(&self) -> bool {
    self.stand.with(|stand| stand.on_its_way.is_some())
  }

  pub fn refused(&self) -> Option<Refusal> {
    self.stand.with(|stand| stand.refused.clone())
  }

  /// While one is on its way it waits, in place of any other that waits.
  pub fn choose(&self, value: T) {
    let can_go = self.truth.change(|stand| {
      stand.refused = None;
      let can_go = stand.on_its_way.is_none();
      if can_go {
        stand.on_its_way = Some(value.clone());
      } else {
        stand.waiting = (stand.on_its_way.as_ref() != Some(&value)).then(|| value.clone());
      }
      can_go
    });
    if can_go {
      self.desk.spawn(self.clone().sends(value));
    }
  }

  pub fn forget(&self) {
    self.truth.change(|stand| stand.refused = None);
  }

  pub fn give_up_what_waits(&self) {
    self.truth.change(|stand| {
      stand.waiting = None;
      stand.refused = None;
    });
  }

  async fn sends(self, first: T) {
    let mut next = Some(first);
    while let Some(value) = next {
      let answer = self.asks(value).await;
      let is_kept = answer.is_ok();
      next = self.truth.change(|stand| {
        stand.on_its_way = stand.waiting.take();
        if stand.on_its_way.is_none() {
          stand.refused = answer.err();
        }
        stand.on_its_way.clone()
      });
      if is_kept && next.is_none() {
        (self.then)();
      }
    }
  }

  async fn asks(&self, value: T) -> Result<(), Refusal> {
    let known = &self.desk.known;
    let is_told = {
      let (kept, value) = (self.kept.clone(), value.clone());
      let before = known.settings().with_untracked(|settings| kept(settings));
      // The runner can make another one of it, such as a name without what cannot be seen.
      move |settings: &Arc<Settings>| {
        let now = kept(settings);
        now != before || now.as_ref() == Some(&value)
      }
    };
    known.ask(Ask::Change((self.change)(value))).await?;
    // The news come after the answer, and without them the old one would stand there once more for a moment.
    tokio::select! {
      () = until(known.settings(), is_told) => {}
      () = self.desk.clock.after(UNTIL_THE_NEWS) => {}
    }
    Ok(())
  }
}
