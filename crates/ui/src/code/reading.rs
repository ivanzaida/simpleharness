use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Deref;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lurq::app::ctx::{Ctx, FocusHandle};
use lurq::app::events::{CopyEvent, EditEvent, MouseEvent};
use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use lurq::layout::layout_kind::ScrollState;

use crate::controls::focus;
use crate::controls::scrolled::Scrolled;
use crate::signals::set;

/// lurq forgets how high the rows are once the list is gone, and with other heights above it the same offset is another line.
#[derive(Clone, Default)]
pub(crate) struct Stood {
  scroll: ScrollState,
  heights: Arc<Mutex<Heights>>,
}

type Heights = HashMap<u64, f32>;

fn number_of(row: impl Hash) -> u64 {
  let mut hasher = DefaultHasher::new();
  row.hash(&mut hasher);
  hasher.finish()
}

impl Stood {
  fn heights(&self) -> MutexGuard<'_, Heights> {
    self.heights.lock().unwrap_or_else(PoisonError::into_inner)
  }

  /// Only once there are more than rows, so that what grows is not gone through with each piece.
  fn keeps_only<K: Hash>(&self, rows: impl ExactSizeIterator<Item = K>) {
    let mut heights = self.heights();
    if heights.len() > rows.len() {
      let there: HashSet<u64> = rows.map(number_of).collect();
      heights.retain(|row, _| there.contains(row));
    }
  }
}

#[derive(Clone)]
pub(crate) struct Reading {
  pub(crate) id: Arc<str>,
  scrolled: Scrolled,
  stood: Stood,
  /// As they were when it came. Those that were measured since then lurq knows by itself.
  heights_before: Arc<Heights>,
  /// lurq selects only in what is built.
  is_all: Signal<bool>,
  focus: FocusHandle,
}

impl Deref for Reading {
  type Target = Scrolled;

  fn deref(&self) -> &Scrolled {
    &self.scrolled
  }
}

impl Reading {
  pub(crate) fn provide(ctx: &mut Ctx, id: Arc<str>, stood: Stood) -> Self {
    let heights_before = Arc::new(stood.heights().clone());
    let reading = Self {
      id,
      scrolled: Scrolled {
        scroll: stood.scroll.clone(),
        ..Scrolled::default()
      },
      stood,
      heights_before,
      is_all: Signal::new(false),
      focus: ctx.focus_handle(),
    };
    ctx.provide(reading.clone());
    reading
  }

  pub(crate) fn of(ctx: &mut Ctx) -> Self {
    ctx.use_context::<Self>().expect("only what provides it mounts lines")
  }

  pub(crate) fn height_before(&self, row: impl Hash) -> Option<f32> {
    let heights = &self.heights_before;
    (!heights.is_empty())
      .then(|| heights.get(&number_of(row)).copied())
      .flatten()
  }

  pub(crate) fn keeps_only<K: Hash>(&self, rows: impl ExactSizeIterator<Item = K>) {
    self.stood.keeps_only(rows);
  }

  /// While a change is compared it stands in no room at all, and there each line is as high as it has words.
  pub(crate) fn is_laid_out(&self, row: impl Hash, element: &ElementRef) {
    if element.is_attached() && element.width() > 0.0 {
      self.stood.heights().insert(number_of(row), element.height());
    }
  }

  pub(crate) fn is_all(&self) -> bool {
    self.is_all.get()
  }

  /// For a button that is gone once it is pressed.
  pub(crate) fn take_focus(&self) {
    self.focus.focus(&self.region);
  }

  pub(crate) fn region(
    &self,
    column: Column,
    label: &Arc<str>,
    copied: impl Fn() -> String + Send + Sync + 'static,
  ) -> Column {
    let [selects, copies, left] = [(); 3].map(|()| self.is_all.clone());
    let pressed = self.clone();
    self
      .around(column, label)
      .focus_visible(|style| style.outline(focus()))
      .id(self.id.clone())
      // It can stand in something that scrolls as well, which would else have its keys.
      .keys_first(true)
      .on_select_all(move |_: EditEvent| set(&selects, true))
      .on_copy(move |event: CopyEvent| {
        if copies.get_untracked() {
          event.set_text(copied());
        }
      })
      .on_mouse_down(move |event: MouseEvent| {
        if pressed.is_pressed_by(&event) {
          set(&pressed.is_all, false);
        }
      })
      .on_blur(move || set(&left, false))
  }
}

#[cfg(test)]
mod tests {
  use super::{Stood, number_of};

  #[test]
  fn code_forgets_the_heights_of_rows_that_are_gone() {
    let stood = Stood::default();
    for first in 0..100 {
      stood.heights().insert(number_of(first + 9), 18.0);
      stood.keeps_only(first..first + 10);
      assert!(stood.heights().len() <= 10);
    }
    assert!(stood.heights().contains_key(&number_of(108)));
  }
}
