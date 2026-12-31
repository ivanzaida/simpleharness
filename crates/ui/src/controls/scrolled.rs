use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lurq::app::ctx::Ctx;
use lurq::app::events::{KeyboardEvent, MouseButton, MouseEvent, ScrollEvent};
use lurq::components::{Column, VirtualizedList};
use lurq::core::{ElementRef, Signal};
use lurq::layout::layout_kind::ScrollState;

/// So near to its end counts for lurq as there.
pub const NEAR: f32 = 2.0;

/// As far as lurq scrolls with an arrow.
const STEP: f32 = 40.0;

#[derive(Clone)]
pub struct Scrolled {
  pub scroll: ScrollState,
  pub region: ElementRef,
  pub covered_below: Signal<f32>,
}

impl Default for Scrolled {
  fn default() -> Self {
    Self {
      scroll: ScrollState::default(),
      region: ElementRef::default(),
      covered_below: Signal::new(0.0),
    }
  }
}

/// lurq calls `on_scroll` of what scrolls within only if that can still go the way that the wheel turns.
#[derive(Clone, Default)]
pub struct WheelWithin(Arc<AtomicBool>);

impl WheelWithin {
  pub fn turns(&self) {
    self.0.store(false, Ordering::Relaxed);
  }

  pub fn is_taken(&self) -> bool {
    self.0.load(Ordering::Relaxed)
  }

  pub(crate) fn takes(ctx: &mut Ctx) -> impl Fn(ScrollEvent) + Clone + Send + Sync + 'static {
    let within = ctx.use_context::<Self>().unwrap_or_default();
    move |event: ScrollEvent| {
      if event.delta_y != 0.0 {
        within.0.store(true, Ordering::Relaxed);
      }
    }
  }
}

impl Scrolled {
  pub fn list<'c, T>(&self, ctx: &'c mut Ctx, items: &Arc<Vec<T>>) -> VirtualizedList<'c, T> {
    let bar = ctx.theme().scrollbar().clone();
    VirtualizedList::new_shared(ctx, items.clone())
      .with_scroll_state(self.scroll.clone())
      .scrollbar(bar)
      .middle_button_autoscroll(true)
  }

  pub fn around(&self, column: Column, label: &str) -> Column {
    let scroll = self.scroll.clone();
    self.around_with_end(column, label, move |end| scroll.set_scroll(scroll.scroll_x(), end))
  }

  /// `to_the_end` is what the End key does, and is told where that is.
  pub fn around_with_end(
    &self,
    column: Column,
    label: &str,
    to_the_end: impl Fn(f32) + Send + Sync + 'static,
  ) -> Column {
    let keyed = self.clone();
    column
      .ref_element(self.region.clone())
      .tab_index(0)
      .describe("a11y_role", "region")
      .describe("a11y_name", label)
      .on_key_down(move |event: KeyboardEvent| {
        if event.focus_within && keyed.takes_key(&event, &to_the_end) {
          event.stop_propagation();
          event.prevent_default();
        }
      })
  }

  pub(crate) fn is_pressed_by(&self, event: &MouseEvent) -> bool {
    event.button == MouseButton::Left && self.scroll.hovered_bar().is_none()
  }

  fn takes_key(&self, event: &KeyboardEvent, to_the_end: &impl Fn(f32)) -> bool {
    let page = self.scroll.viewport_height() - self.covered_below.get_untracked();
    let most = self.scroll.content_height() - self.scroll.viewport_height();
    if most <= 0.0 || event.ctrl || event.alt || event.meta {
      return false;
    }
    let at = self.scroll.scroll_y();
    let to = match (event.key.as_str(), event.shift) {
      ("ArrowDown", false) => at + STEP,
      ("ArrowUp", false) => at - STEP,
      ("PageDown", false) => at + page,
      ("PageUp", false) => at - page,
      // A button takes it to be pressed.
      (" ", false) if !event.focus_takes_enter => at + page,
      (" ", true) if !event.focus_takes_enter => at - page,
      ("Home", false) => 0.0,
      ("End", false) => {
        to_the_end(most);
        return true;
      }
      _ => return false,
    };
    self.scroll.set_scroll(self.scroll.scroll_x(), to.clamp(0.0, most));
    true
  }
}
