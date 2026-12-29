use std::ops::Deref;
use std::sync::Arc;

use lurq::app::ctx::{Ctx, FocusHandle};
use lurq::app::events::{CopyEvent, EditEvent, MouseEvent};
use lurq::components::Column;
use lurq::core::Signal;

use crate::controls::focus;
use crate::controls::scrolled::Scrolled;
use crate::signals::set;

#[derive(Clone)]
pub(crate) struct Reading {
  pub(crate) id: Arc<str>,
  scrolled: Scrolled,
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
  pub(crate) fn provide(ctx: &mut Ctx, id: Arc<str>) -> Self {
    let reading = Self {
      id,
      scrolled: Scrolled::default(),
      is_all: Signal::new(false),
      focus: ctx.focus_handle(),
    };
    ctx.provide(reading.clone());
    reading
  }

  pub(crate) fn of(ctx: &mut Ctx) -> Self {
    ctx.use_context::<Self>().expect("only what provides it mounts lines")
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
