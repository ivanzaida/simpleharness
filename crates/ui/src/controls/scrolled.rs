use std::ops::Range;
use std::sync::{Arc, Weak};

use lurq::app::ctx::Ctx;
use lurq::app::events::{KeyboardEvent, MouseButton, MouseEvent, ScrollEvent};
use lurq::components::{Column, VirtualizedList};
use lurq::core::{ElementRef, Ref, Signal};
use lurq::layout::layout_kind::ScrollState;

use super::focus;
use crate::signals::set;

/// So near to its end counts for lurq as there.
pub const NEAR: f32 = 2.0;

/// As far as lurq scrolls with an arrow.
const STEP: f32 = 40.0;

/// So far beside what is in view lurq builds by itself.
const BESIDE: f32 = 256.0;

const FARTHEST: f32 = 32.0 * BESIDE;

/// What is selected of a row is lost once lurq builds it no longer. So all that was in view since the last press stays
/// built, if it is not too far away.
#[derive(Clone)]
pub struct Scrolled {
  pub scroll: ScrollState,
  pub region: ElementRef,
  beside: Signal<f32>,
  since_press: Ref<Option<Seen>>,
  rows: Ref<Vec<Weak<ElementRef>>>,
}

#[derive(Clone)]
struct Seen {
  range: Range<f32>,
  anchor: Option<Anchor>,
}

/// All of it moves once something above is measured, comes or is dropped.
#[derive(Clone)]
struct Anchor {
  row: Weak<ElementRef>,
  top: f32,
}

impl Default for Scrolled {
  fn default() -> Self {
    Self {
      scroll: ScrollState::new(),
      region: ElementRef::new(),
      beside: Signal::new(BESIDE),
      since_press: Ref::new(None),
      rows: Ref::new(Vec::new()),
    }
  }
}

impl Scrolled {
  pub fn list<'c, T>(&self, ctx: &'c mut Ctx, items: &Arc<Vec<T>>) -> VirtualizedList<'c, T> {
    let bar = ctx.theme().scrollbar().clone();
    let turned = self.clone();
    VirtualizedList::new_shared(ctx, items.clone())
      .with_scroll_state(self.scroll.clone())
      .scrollbar(bar)
      .overscan_px(self.beside.get())
      .middle_button_autoscroll(true)
      // It is told before a wheel's turn moves anything.
      .on_scroll(move |event: ScrollEvent| turned.goes_to(turned.scroll.scroll_target().1 - event.delta_y))
  }

  /// lurq moves the view over the rows while it lays out what has come or gone, which is too late to keep more of them.
  pub fn beside_once_at(&self, y: f32) -> f32 {
    let seen = self.since_press.with(|seen| seen.as_ref().map(|seen| seen.range.start));
    let far = seen.map_or(0.0, |start| y - start + BESIDE);
    enough_for(far).max(self.beside.get())
  }

  pub fn around(&self, column: Column, label: &str) -> Column {
    let [keyed, pressed] = [(); 2].map(|()| self.clone());
    column
      .ref_element(self.region.clone())
      .tab_index(0)
      .describe("a11y_role", "region")
      .describe("a11y_name", label)
      .focus_visible(|style| style.outline(focus()))
      .on_key_down(move |event: KeyboardEvent| {
        if event.focus_within && keyed.takes_key(&event) {
          event.stop_propagation();
          event.prevent_default();
        }
      })
      .on_mouse_down(move |event: MouseEvent| pressed.takes_press(&event))
  }

  pub fn has_row(&self, row: &Arc<ElementRef>) {
    self.rows.update(|rows| {
      rows.retain(|row| row.strong_count() > 0);
      rows.push(Arc::downgrade(row));
    });
  }

  /// Only for what gives its rows to `has_row`.
  pub fn after_layout(&self) {
    let Some(Seen { range, anchor }) = self.since_press.get() else {
      return;
    };
    let Some((was, row)) = anchor.and_then(|was| Some((was.top, was.row.upgrade()?))) else {
      self.forgets();
      return;
    };
    let is = self.anchor(&row);
    let moved = is.top - was;
    self.since_press.set(Some(Seen {
      range: range.start + moved..range.end + moved,
      anchor: Some(is),
    }));
    self.goes_to(self.scroll.scroll_y());
  }

  pub fn forgets(&self) {
    self.since_press.set(None);
    // Also if it is the same: more can have been built for what was coming.
    self.beside.set(BESIDE);
  }

  pub(crate) fn is_pressed_by(&self, event: &MouseEvent) -> bool {
    event.button == MouseButton::Left && self.scroll.hovered_bar().is_none()
  }

  fn takes_press(&self, event: &MouseEvent) {
    let goes_on = (event.shift || event.ctrl) && self.since_press.with(Option::is_some);
    if goes_on || !self.is_pressed_by(event) {
      return;
    }
    let at = self.scroll.scroll_y();
    self.since_press.set(Some(Seen {
      range: at..at,
      anchor: self.first_row_in_view(),
    }));
    set(&self.beside, BESIDE);
  }

  fn first_row_in_view(&self) -> Option<Anchor> {
    let rows: Vec<_> = self.rows.with(|rows| rows.iter().filter_map(Weak::upgrade).collect());
    let in_view = rows.iter().filter(|row| row.y() + row.height() > self.region.y());
    let first = in_view.min_by(|one, other| one.y().total_cmp(&other.y()))?;
    Some(self.anchor(first))
  }

  fn anchor(&self, row: &Arc<ElementRef>) -> Anchor {
    Anchor {
      row: Arc::downgrade(row),
      top: self.scroll.scroll_y() + row.y() - self.region.y(),
    }
  }

  fn takes_key(&self, event: &KeyboardEvent) -> bool {
    let page = self.scroll.viewport_height();
    let most = self.scroll.content_height() - page;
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
      ("End", false) => most,
      _ => return false,
    };
    self.goes_to(to);
    self.scroll.set_scroll(self.scroll.scroll_x(), to.clamp(0.0, most));
    true
  }

  fn goes_to(&self, y: f32) {
    let Some(Seen { range: seen, anchor }) = self.since_press.get() else {
      return;
    };
    let y = y
      .min(self.scroll.content_height() - self.scroll.viewport_height())
      .max(0.0);
    let seen = seen.start.min(y)..seen.end.max(y);
    let far = (y - seen.start).max(seen.end - y) + BESIDE;
    if far > FARTHEST {
      self.forgets();
      return;
    }
    self.since_press.set(Some(Seen { range: seen, anchor }));
    set(&self.beside, enough_for(far).max(self.beside.get_untracked()));
  }
}

/// In few steps, for with each of them all of the list is rendered.
fn enough_for(far: f32) -> f32 {
  let mut beside = BESIDE;
  while beside < far.min(FARTHEST) {
    beside *= 2.0;
  }
  beside
}
