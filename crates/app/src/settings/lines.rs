use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lurq::app::ctx::{Ctx, FocusHandle};
use lurq::core::{Effect, ElementRef};

use crate::desk::Desk;
use crate::place::Dialog;

#[derive(Clone)]
pub struct Lines(Arc<Inner>);

struct Inner {
  focus: FocusHandle,
  adds: ElementRef,
  controls: Mutex<HashMap<String, Vec<ElementRef>>>,
}

#[derive(Default)]
struct Before {
  ids: Vec<String>,
  asks_about: Option<String>,
}

impl Lines {
  pub fn provide(ctx: &mut Ctx) -> Self {
    let lines = Self(Arc::new(Inner {
      focus: ctx.focus_handle(),
      adds: ElementRef::new(),
      controls: Mutex::default(),
    }));
    ctx.provide(lines.clone());
    lines
  }

  pub fn of(ctx: &mut Ctx) -> Self {
    ctx
      .use_context::<Self>()
      .expect("what holds the lines provides the way from one to the next")
  }

  pub fn adds(&self) -> &ElementRef {
    &self.0.adds
  }

  /// Of several controls the focus goes to the first that is there.
  pub fn are_led_to(&self, id: &str, controls: impl IntoIterator<Item = ElementRef>) {
    self.controls().insert(id.to_owned(), controls.into_iter().collect());
  }

  pub fn leads_to_next<'l>(&self, below: impl IntoIterator<Item = &'l String>) {
    let next = {
      let controls = self.controls();
      let mut below = below.into_iter().filter_map(|id| controls.get(id)).flatten();
      below.find(|control| control.is_attached()).cloned()
    };
    self.0.focus.focus(next.as_ref().unwrap_or(&self.0.adds));
  }

  pub fn leads_on_after_removal(
    &self,
    desk: &Desk,
    ids: impl Fn() -> Vec<String> + Send + Sync + 'static,
    asks_about: impl Fn(&Dialog) -> Option<&String> + Send + Sync + 'static,
  ) -> Effect {
    let (dialogs, lines, before) = (desk.dialogs.clone(), self.clone(), Mutex::new(Before::default()));
    Effect::new(move || {
      let ids = ids();
      let asked = dialogs
        .all()
        .with(|all| all.iter().find_map(|opened| asks_about(opened.dialog()).cloned()));
      let mut before = before.lock().unwrap_or_else(PoisonError::into_inner);
      let is_gone = |id: &String| !ids.contains(id);
      // While a dialog asks about a line, the focus is in there.
      let gone = before
        .ids
        .iter()
        .position(|id| is_gone(id) && (before.asks_about.as_ref() == Some(id) || lines.has_focus(id)));
      if let Some(gone) = gone {
        lines.leads_to_next(before.ids[gone + 1..].iter().filter(|id| !is_gone(id)));
      }
      *before = Before { ids, asks_about: asked };
    })
  }

  fn has_focus(&self, id: &str) -> bool {
    let controls = self.controls();
    let mut controls = controls.get(id).into_iter().flatten();
    controls.any(|control| control.focus_signal().get_untracked())
  }

  fn controls(&self) -> MutexGuard<'_, HashMap<String, Vec<ElementRef>>> {
    self.0.controls.lock().unwrap_or_else(PoisonError::into_inner)
  }
}
