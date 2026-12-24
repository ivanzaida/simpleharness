use std::time::Duration;

use lurq::components::{Row, Text};
use lurq::core::{Effect, Signal};
use lurq::node::dimension::Dimension;
use lurq::ui::Button;
use simpleharness_link::messages::Ask;
use simpleharness_link::settings::{Change, Settings};
use simpleharness_ui::dialog;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{Handle, Menu};
use simpleharness_ui::signals::until;

use crate::desk::Desk;
use crate::errand::Errand;

const PATIENCE: Duration = Duration::from_secs(1);

pub struct Choice<T> {
  desk: Desk,
  chosen: Signal<Option<T>>,
  errand: Errand,
}

impl<T: Clone + Send + Sync + 'static> Choice<T> {
  pub fn new(desk: &Desk) -> Self {
    Self {
      desk: desk.clone(),
      chosen: Signal::new(None),
      errand: Errand::default(),
    }
  }

  pub fn or(&self, kept: T) -> T {
    self.chosen.get().unwrap_or(kept)
  }

  pub fn is_busy(&self) -> bool {
    self.errand.is_busy()
  }

  pub fn refused(&self, words: &Words) -> Option<Text> {
    refused(words, &self.errand)
  }

  pub fn choose(&self, chosen: T, change: Change, is_kept: impl Fn(&Settings) -> bool + Send + Sync + 'static) {
    if self.errand.is_busy() {
      return;
    }
    let known = self.desk.known.clone();
    if known.settings().with_untracked(|settings| is_kept(settings)) {
      self.errand.forget();
      return;
    }
    self.chosen.set(Some(chosen));
    let (chosen, clock) = (self.chosen.clone(), self.desk.clock.clone());
    let changing = async move {
      let answer = known.ask(Ask::Change(change)).await;
      if answer.is_ok() {
        // The settings do not come with the answer, and until they are there the old ones would be shown again.
        tokio::select! {
          () = until(known.settings(), move |settings| is_kept(settings)) => {}
          () = clock.after(PATIENCE) => {}
        }
      }
      chosen.set(None);
      answer
    };
    self.errand.run(&self.desk, changing, drop);
  }
}

impl<T> Clone for Choice<T> {
  fn clone(&self) -> Self {
    Self {
      desk: self.desk.clone(),
      chosen: self.chosen.clone(),
      errand: self.errand.clone(),
    }
  }
}

pub fn refused(words: &Words, errand: &Errand) -> Option<Text> {
  errand.refused().map(|why| dialog::refused(&words.told(&why.told)))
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
