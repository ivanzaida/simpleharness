use std::ops::Range;
use std::sync::Arc;

use lurq::app::ctx::Ctx;
use simpleharness_link::visible::seen;

use crate::command_menu::{Offers, Takes};

/// The box takes it from whoever is around, as it does with `Drops`. Without one `/` is a sign like any other.
#[derive(Clone)]
pub struct Slash(pub Arc<dyn Commands>);

pub trait Commands: Send + Sync + 'static {
  fn looks_again(&self);

  /// Called in the render of the menu, which renders again with all that is read here.
  fn offers(&self, ctx: &mut Ctx, letters: &str) -> Offers;

  /// Called in a memo and for the colours of the text, so it reads its signals each time.
  fn counts(&self, text: &str) -> Option<Counts>;

  /// As in the line of the menu. Called in a render, which renders again with all that is read here.
  fn why_not(&self, ctx: &mut Ctx, id: &str) -> Option<Arc<str>>;

  fn becomes(&self, id: &str) -> Arc<str>;

  /// Once one that [`Takes::Stands`] is in the box, or one that [`Takes::Acts`] has gone from it.
  fn is_taken(&self, id: &str);

  /// Without this it does not wait for a list either, or it would act by itself once that is there.
  fn lets_enter_act(&self) -> bool {
    true
  }

  /// Before the text has it.
  fn hears_edit(&self, edit: &Edit<'_>);
}

pub struct Edit<'e> {
  pub before: &'e str,
  pub after: &'e str,
  pub how: How,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum How {
  /// With Ctrl+Z or Ctrl+Y, which know nothing but texts.
  BringsBack,
  Writes {
    in_place_of: Range<usize>,
    /// Or deleting. Then Ctrl+Z never brings back the text before it, but the one from before all of that.
    goes_on_typing: bool,
  },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Counts {
  pub id: Arc<str>,
  pub until_byte: usize,
  pub takes: Takes,
  pub needs_words: bool,
  pub hint: Option<Arc<str>>,
  pub note: Option<Arc<str>>,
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
    let has_words = || !seen(&text[counts.until_byte..]).all(char::is_whitespace);
    Self {
      can_go: counts.is_possible && (!counts.needs_words || has_words()),
      counts,
    }
  }

  pub fn acts(&self) -> bool {
    self.counts.takes != Takes::Stands
  }
}
