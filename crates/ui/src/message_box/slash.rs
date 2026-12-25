use std::sync::Arc;

use lurq::app::ctx::Ctx;
use simpleharness_link::visible::seen;

use crate::command_menu::{Offers, Takes};

/// What `/` begins. The box takes it from whoever is around, as it does with `Drops`. Without one the sign is like any other.
#[derive(Clone)]
pub struct Slash(pub Arc<dyn Commands>);

pub trait Commands: Send + Sync + 'static {
  /// Somebody looks for one, and what there is can have changed since the last time.
  fn looks_again(&self);

  /// Called in the render of the menu, which renders again with all that is read here.
  fn offers(&self, ctx: &mut Ctx, letters: &str) -> Offers;

  /// Called in a memo and for the colours of the text, so it reads no text of ours, and reads its signals each time.
  fn counts(&self, text: &str) -> Option<Counts>;

  /// The words that take the place of one that [`Takes::Becomes`] something.
  fn becomes(&self, id: &str) -> Arc<str>;

  /// Before one that [`Takes::Stands`] comes into the box, and once one that [`Takes::Acts`] has gone from it.
  fn is_taken(&self, id: &str);
}

/// The command that a text begins with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Counts {
  pub id: Arc<str>,
  /// In bytes, from the beginning of the text.
  pub until: usize,
  pub takes: Takes,
  pub needs_words: bool,
  pub is_possible: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Counted {
  pub counts: Counts,
  pub can_go: bool,
}

impl Counted {
  pub fn of(text: &str, counts: Counts) -> Self {
    // The runner counts what nobody can see as nothing.
    let has_words = || !seen(&text[counts.until..]).all(char::is_whitespace);
    Self {
      can_go: counts.is_possible && (!counts.needs_words || has_words()),
      counts,
    }
  }

  pub fn acts(&self) -> bool {
    self.counts.takes != Takes::Stands
  }
}
