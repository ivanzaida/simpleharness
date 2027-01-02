use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use lurq::components::{Column, Row, Text};
use lurq::core::{Effect, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::Button;
use simpleharness_link::messages::{Ask, Refusal};
use simpleharness_link::settings::{Change, Settings};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::dialog;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{Handle, Menu};
use simpleharness_ui::motion::{ComeAndGo, come_and_go};
use simpleharness_ui::signals::{Truth, set, until};
use simpleharness_ui::theme::Space;

use crate::desk::Desk;
use crate::known::{ForAll, Known};

const PATIENCE: Duration = Duration::from_secs(1);

/// They outlive the pages: one can be left and opened again before the runner has answered.
#[derive(Default)]
pub struct Choices(Mutex<HashMap<(TypeId, String), Box<dyn Any + Send + Sync>>>);

pub struct Choice<T> {
  desk: Desk,
  kept: Arc<Kept<T>>,
  then: Arc<dyn Fn() + Send + Sync>,
}

struct Kept<T> {
  presses: Truth<Presses<T>, Stands<T>>,
  stands: Signal<Stands<T>>,
  is_refusal_seen: AtomicBool,
}

#[derive(Clone, PartialEq)]
struct Stands<T> {
  chosen: Option<T>,
  refused: Option<Refusal>,
}

struct Presses<T> {
  stands: Stands<T>,
  /// The runner is asked for one after the other, or an older press could be what counts in the end.
  next: Option<Wish>,
}

struct Wish {
  change: Change,
  is_kept: Box<dyn Fn(&Settings) -> bool + Send + Sync>,
}

impl Choices {
  fn of<T: Clone + PartialEq + Send + Sync + 'static>(&self, what: String) -> Arc<Kept<T>> {
    let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
    let kept = all
      .entry((TypeId::of::<T>(), what))
      .or_insert_with(|| Box::new(Arc::new(Kept::<T>::new())));
    kept
      .downcast_ref::<Arc<Kept<T>>>()
      .expect("its type is in the key")
      .clone()
  }
}

impl<T: Clone + PartialEq + Send + Sync + 'static> Kept<T> {
  fn new() -> Self {
    let stands = Stands {
      chosen: None,
      refused: None,
    };
    let presses = Presses {
      stands: stands.clone(),
      next: None,
    };
    let stands = Signal::new(stands);
    let shown = stands.clone();
    Self {
      presses: Truth::new(
        presses,
        |presses| presses.stands.clone(),
        move |stands| set(&shown, stands),
      ),
      stands,
      is_refusal_seen: AtomicBool::new(false),
    }
  }
}

impl<T: Clone + PartialEq + Send + Sync + 'static> Choice<T> {
  pub fn of(desk: &Desk, what: impl Into<String>) -> Self {
    let own = Self {
      desk: desk.clone(),
      kept: desk.choices.of(what.into()),
      then: Arc::new(|| {}),
    };
    // A refusal that a page has shown goes with that page.
    if own.kept.is_refusal_seen.load(Ordering::Relaxed) {
      own.forget_the_refusal();
    }
    own
  }

  /// It runs once the last choice is kept, and not after one that is followed by another or was refused.
  pub fn then(self, then: impl Fn() + Send + Sync + 'static) -> Self {
    Self {
      then: Arc::new(then),
      ..self
    }
  }

  /// `None` once the settings have it.
  pub fn chosen(&self) -> Option<T> {
    self.kept.stands.with(|stands| stands.chosen.clone())
  }

  pub fn or(&self, kept: T) -> T {
    self.chosen().unwrap_or(kept)
  }

  pub fn is_busy(&self) -> bool {
    self.kept.stands.with(|stands| stands.chosen.is_some())
  }

  pub fn refused(&self, words: &Words) -> Option<Text> {
    refused(words, self.why_refused())
  }

  pub fn why_refused(&self) -> Option<Refusal> {
    let refused = self.kept.stands.with(|stands| stands.refused.clone());
    self.kept.is_refusal_seen.store(refused.is_some(), Ordering::Relaxed);
    refused
  }

  pub fn forget_the_refusal(&self) {
    self.kept.presses.change(|presses| presses.stands.refused = None);
  }

  pub fn choose(&self, chosen: T, change: Change, is_kept: impl Fn(&Settings) -> bool + Send + Sync + 'static) {
    let (known, clock) = (self.desk.known.clone(), self.desk.clock.clone());
    let wish = Wish {
      change,
      is_kept: Box::new(is_kept),
    };
    let settings = known.settings().get_untracked();
    let mut next = self
      .kept
      .presses
      .change(|presses| presses.takes(chosen, wish, &settings));
    if next.is_none() {
      return;
    }
    let (desk, kept, then) = (self.desk.clone(), self.kept.clone(), self.then.clone());
    self.desk.spawn(async move {
      while let Some(Wish { change, is_kept }) = next {
        let for_all = ForAll::of(&change);
        let refused = ask_and_wait(&known, &clock, change, is_kept).await.err();
        let was_kept = refused.is_none();
        if let Some(setting) = for_all.filter(|_| was_kept) {
          let others = desk.all().into_iter().filter(|other| *other != desk);
          others.for_each(|other| other.known.takes_over(setting));
        }
        next = kept.presses.change(|presses| presses.ends(refused));
        if was_kept && next.is_none() {
          then();
        }
      }
    });
  }
}

impl<T: PartialEq> Presses<T> {
  fn takes(&mut self, chosen: T, wish: Wish, settings: &Settings) -> Option<Wish> {
    if let Some(last) = &mut self.stands.chosen {
      if *last != chosen {
        *last = chosen;
        self.next = Some(wish);
      }
      return None;
    }
    self.stands.refused = None;
    if (wish.is_kept)(settings) {
      return None;
    }
    self.stands.chosen = Some(chosen);
    Some(wish)
  }

  fn ends(&mut self, refused: Option<Refusal>) -> Option<Wish> {
    if self.next.is_none() {
      self.stands = Stands { chosen: None, refused };
    }
    self.next.take()
  }
}

impl<T> Clone for Choice<T> {
  fn clone(&self) -> Self {
    Self {
      desk: self.desk.clone(),
      kept: self.kept.clone(),
      then: self.then.clone(),
    }
  }
}

/// The settings do not come with the answer, and until they are there the old ones would be shown again.
pub async fn ask_and_wait(
  known: &Known,
  clock: &Clock,
  change: Change,
  is_kept: impl Fn(&Settings) -> bool + Send + Sync + 'static,
) -> Result<(), Refusal> {
  known.ask(Ask::Change(change)).await?;
  tokio::select! {
    () = until(known.settings(), move |settings| is_kept(settings)) => {}
    () = clock.after(PATIENCE) => {}
  }
  Ok(())
}

pub fn refused(words: &Words, refusal: Option<Refusal>) -> Option<Text> {
  refusal.map(|why| dialog::refused(&words.told(&why.told)))
}

pub fn with_refusal(section: Column, refused: Option<impl Into<Element>>) -> ComeAndGo {
  come_and_go("section")
    .gap(Space::Sm)
    .row("section", section)
    .row_if("refused", refused)
}

/// A menu lies over the page, so it can be pressed even while that is dimmed.
pub fn closes_without_a_runner(desk: &Desk, menu: &Handle) -> Effect {
  let (known, menu) = (desk.known.clone(), menu.clone());
  Effect::new(move || {
    if known.is_away() {
      menu.close();
    }
  })
}

/// The name of an account can be longer than the page is wide. The button says only what is chosen, so whoever hears the
/// page needs the name of the setting with it.
pub fn with_menu(setting: &str, button: Button, menu: Menu) -> Row {
  Row::new()
    .describe("a11y_role", "group")
    .describe("a11y_name", setting)
    .min_width(0.0)
    .max_width(Dimension::Pct(60.0))
    .flex_shrink(1.0)
    .child(button)
    .child(menu)
}
