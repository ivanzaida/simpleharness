use std::sync::Arc;

use lurq::app::ctx::{Ctx, FocusHandle};
use lurq::app::events::{CopyEvent, EditEvent, KeyboardEvent, MouseEvent};
use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use lurq::layout::layout_kind::ScrollState;

use crate::controls::focus;
use crate::signals::set;

/// As far as lurq scrolls with an arrow.
const STEP: f32 = 40.0;

#[derive(Clone)]
pub(crate) struct Reading {
  pub(crate) id: Arc<str>,
  pub(crate) scroll: ScrollState,
  /// lurq selects only in what is built.
  is_all: Signal<bool>,
  region: ElementRef,
  focus: FocusHandle,
}

impl Reading {
  pub(crate) fn provide(ctx: &mut Ctx, id: Arc<str>) -> Self {
    let reading = Self {
      id,
      scroll: ScrollState::new(),
      is_all: Signal::new(false),
      region: ElementRef::new(),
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
    let scroll = self.scroll.clone();
    let [selects, copies, pressed, left] = [(); 4].map(|()| self.is_all.clone());
    column
      .id(self.id.clone())
      .ref_element(self.region.clone())
      .tab_index(0)
      .describe("a11y_role", "region")
      .describe("a11y_name", label.clone())
      .focus_visible(|style| style.outline(focus()))
      .on_key_down(move |event: KeyboardEvent| {
        if event.focus_within && scrolls(&scroll, &event) {
          event.stop_propagation();
          event.prevent_default();
        }
      })
      .on_select_all(move |_: EditEvent| set(&selects, true))
      .on_copy(move |event: CopyEvent| {
        if copies.get_untracked() {
          event.set_text(copied());
        }
      })
      .on_mouse_down(move |_: MouseEvent| set(&pressed, false))
      .on_blur(move || set(&left, false))
  }
}

fn scrolls(state: &ScrollState, event: &KeyboardEvent) -> bool {
  let page = state.viewport_height();
  let most = state.content_height() - page;
  if most <= 0.0 || event.ctrl || event.alt || event.meta {
    return false;
  }
  let at = state.scroll_y();
  let to = match (event.key.as_str(), event.shift) {
    ("ArrowDown", false) => at + STEP,
    ("ArrowUp", false) => at - STEP,
    ("PageDown", false) => at + page,
    ("PageUp", false) => at - page,
    // A button takes it to be pressed.
    (" ", false) if !event.focus_takes_enter => at + page,
    (" ", true) if !event.focus_takes_enter => at - page,
    ("Home", false) => 0.0,
    ("End", false) => most,
    _ => return false,
  };
  state.set_scroll(state.scroll_x(), to.clamp(0.0, most));
  true
}
