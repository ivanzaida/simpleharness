use std::ops::Range;
use std::sync::{Arc, Weak};

use lurq::app::ctx::{Ctx, FocusHandle};
use lurq::app::events::{CopyEvent, EditEvent, KeyboardEvent, MouseButton, MouseEvent, ScrollEvent};
use lurq::components::{Column, VirtualizedList};
use lurq::core::{ElementRef, Ref, Signal};
use lurq::layout::layout_kind::ScrollState;

use crate::controls::focus;
use crate::signals::set;

/// As far as lurq scrolls with an arrow.
const STEP: f32 = 40.0;

/// So far beside what is in view lurq builds by itself.
const BESIDE: f32 = 256.0;

const FARTHEST: f32 = 32.0 * BESIDE;

#[derive(Clone)]
pub(crate) struct Reading {
  pub(crate) id: Arc<str>,
  pub(crate) scroll: ScrollState,
  /// lurq selects only in what is built.
  is_all: Signal<bool>,
  /// What is selected of a line is lost once it is no longer built. So all that was in view since the last press stays
  /// built, for as long as it is not too far away.
  beside: Signal<f32>,
  since_press: Ref<Option<Seen>>,
  rows: Ref<Vec<Weak<ElementRef>>>,
  region: ElementRef,
  focus: FocusHandle,
}

#[derive(Clone)]
struct Seen {
  range: Range<f32>,
  anchor: Option<Anchor>,
}

/// What stands above it can be dropped while one reads.
#[derive(Clone)]
struct Anchor {
  row: Weak<ElementRef>,
  top: f32,
}

impl Reading {
  pub(crate) fn provide(ctx: &mut Ctx, id: Arc<str>) -> Self {
    let reading = Self {
      id,
      scroll: ScrollState::new(),
      is_all: Signal::new(false),
      beside: Signal::new(BESIDE),
      since_press: Ref::new(None),
      rows: Ref::new(Vec::new()),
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

  pub(crate) fn list<'c, T>(&self, ctx: &'c mut Ctx, items: &Arc<Vec<T>>) -> VirtualizedList<'c, T> {
    let bar = ctx.theme().scrollbar().clone();
    let reading = self.clone();
    VirtualizedList::new_shared(ctx, items.clone())
      .with_scroll_state(self.scroll.clone())
      .scrollbar(bar)
      .overscan_px(self.beside.get())
      // It is told before a wheel's turn moves anything.
      .on_scroll(move |event: ScrollEvent| reading.goes_to(reading.scroll.scroll_target().1 - event.delta_y))
  }

  /// lurq moves the view over the rows while it lays out what has come or gone, which is too late to keep more of them.
  pub(crate) fn beside_once_at(&self, y: f32) -> f32 {
    let seen = self.since_press.with(|seen| seen.as_ref().map(|seen| seen.range.start));
    let far = seen.map_or(0.0, |start| y - start + BESIDE);
    enough_for(far).max(self.beside.get())
  }

  fn takes_press(&self, event: &MouseEvent) {
    if event.button != MouseButton::Left || self.scroll.hovered_bar().is_some() {
      return;
    }
    set(&self.is_all, false);
    let goes_on = event.shift || event.ctrl;
    if !goes_on || self.since_press.with(Option::is_none) {
      let at = self.scroll.scroll_y();
      self.since_press.set(Some(Seen {
        range: at..at,
        anchor: self.first_row_in_view(),
      }));
      set(&self.beside, BESIDE);
    }
  }

  pub(crate) fn has_row(&self, row: &Arc<ElementRef>) {
    self.rows.update(|rows| {
      rows.retain(|row| row.strong_count() > 0);
      rows.push(Arc::downgrade(row));
    });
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

  /// Only for what gives its rows to `has_row`.
  pub(crate) fn after_layout(&self) {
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

  fn forgets(&self) {
    self.since_press.set(None);
    // Also if it is the same: more can have been built for what was coming.
    self.beside.set(BESIDE);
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
    let [scrolled, pressed] = [(); 2].map(|()| self.clone());
    column
      .id(self.id.clone())
      .ref_element(self.region.clone())
      .tab_index(0)
      .describe("a11y_role", "region")
      .describe("a11y_name", label.clone())
      .focus_visible(|style| style.outline(focus()))
      .on_key_down(move |event: KeyboardEvent| {
        if event.focus_within && scrolled.scrolls(&event) {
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
      .on_mouse_down(move |event: MouseEvent| pressed.takes_press(&event))
      .on_blur(move || set(&left, false))
  }

  fn scrolls(&self, event: &KeyboardEvent) -> bool {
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
}

/// In few steps, for with each of them all of the list is rendered.
fn enough_for(far: f32) -> f32 {
  let mut beside = BESIDE;
  while beside < far.min(FARTHEST) {
    beside *= 2.0;
  }
  beside
}
