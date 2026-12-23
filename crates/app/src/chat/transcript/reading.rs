use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lurq::app::events::{KeyboardEvent, MouseButton, MouseEvent};
use lurq::core::{ElementRef, Signal};
use lurq::layout::layout_kind::ScrollState;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Space;

use crate::story::Key;

/// So near to its end counts for lurq as there.
const NEAR: f32 = 2.0;

/// As far as lurq scrolls with an arrow.
const STEP: f32 = 40.0;

/// So far beside what is in view lurq builds by itself.
const BESIDE: f32 = 256.0;

const FARTHEST: f32 = 32.0 * BESIDE;

/// Kept with the chat, so that it is found again where it was left.
#[derive(Clone)]
pub struct Reading(Arc<Inner>);

struct Inner {
  scroll: ScrollState,
  region: ElementRef,
  is_away: Signal<bool>,
  /// What is selected of a line is lost once lurq builds it no longer. So all that was in view since the last press stays
  /// built, if it is not too far away.
  beside: Signal<f32>,
  kept: Mutex<Kept>,
}

struct Kept {
  heights: HashMap<Key, f32>,
  y: f32,
  is_at_end: bool,
  /// With the height that it had.
  opens: Option<(ElementRef, f32)>,
  since_press: Option<Range<f32>>,
}

impl PartialEq for Reading {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

impl Default for Reading {
  fn default() -> Self {
    let scroll = ScrollState::new();
    scroll.set_sticks_to_end(true);
    scroll.scroll_to_bottom_pending();
    Self(Arc::new(Inner {
      scroll,
      region: ElementRef::new(),
      is_away: Signal::new(false),
      beside: Signal::new(BESIDE),
      kept: Mutex::new(Kept {
        heights: HashMap::new(),
        y: 0.0,
        is_at_end: true,
        opens: None,
        since_press: None,
      }),
    }))
  }
}

impl Reading {
  pub fn scroll(&self) -> &ScrollState {
    &self.0.scroll
  }

  pub fn region(&self) -> &ElementRef {
    &self.0.region
  }

  pub fn is_away(&self) -> &Signal<bool> {
    &self.0.is_away
  }

  pub fn beside(&self) -> &Signal<f32> {
    &self.0.beside
  }

  pub fn to_the_end(&self) {
    self.0.scroll.scroll_to_bottom_pending();
  }

  pub fn measured(&self, line: Key, height: f32) {
    self.lock().heights.insert(line, height);
  }

  /// With another height than it had, a line that is not built yet would move all that stands below it.
  pub fn height(&self, line: Key) -> Option<f32> {
    self.lock().heights.get(&line).copied()
  }

  pub fn comes_back(&self) {
    let mut kept = self.lock();
    (kept.opens, kept.since_press) = (None, None);
    drop(kept);
    self.0.scroll.set_sticks_to_end(true);
    set(&self.0.beside, BESIDE);
  }

  /// What is opened at the end would push its own line away from under the pointer. So nothing moves then but what has to,
  /// for it to be seen.
  pub fn opens(&self, step: &ElementRef) {
    let scroll = &self.0.scroll;
    scroll.set_sticks_to_end(false);
    // lurq also stays where it was asked to go, until it is asked for something else.
    scroll.set_scroll_pending(0.0, scroll.scroll_y());
    self.lock().opens = Some((step.clone(), step.height()));
  }

  /// lurq itself does not stay at the end if all has fitted before.
  pub fn settle(&self) {
    let scroll = &self.0.scroll;
    let opens = self.lock().opens.take();
    if let Some((step, before)) = &opens {
      if step.is_attached() && step.height() == *before {
        self.lock().opens = opens;
        return;
      }
      self.reveal(step);
    }
    let (y, goes_to) = (scroll.scroll_y(), scroll.scroll_target().1);
    let left = scroll.content_height() - scroll.viewport_height() - y;
    let (is_at_end, is_left_behind) = {
      let mut kept = self.lock();
      let goes_up = goes_to.min(y) < kept.y - NEAR / 2.0;
      let is_left_behind = opens.is_none() && kept.is_at_end && left > NEAR && !goes_up;
      kept.y = y;
      kept.is_at_end = left <= NEAR || is_left_behind;
      (kept.is_at_end, is_left_behind)
    };
    if is_left_behind {
      self.to_the_end();
    }
    set(&self.0.is_away, !is_at_end);
  }

  fn reveal(&self, step: &ElementRef) {
    let scroll = &self.0.scroll;
    scroll.set_sticks_to_end(true);
    let (step, view) = (step.bounds(), self.0.region.bounds());
    let below = step.y + step.height + Space::Lg.px() - view.y - view.height;
    let by = below.min(step.y - view.y);
    if by > 0.0 {
      scroll.set_scroll(0.0, scroll.scroll_y() + by);
    }
  }

  pub fn takes_press(&self, event: &MouseEvent) {
    if event.button != MouseButton::Left || self.0.scroll.hovered_bar().is_some() {
      return;
    }
    let mut kept = self.lock();
    if event.shift && kept.since_press.is_some() {
      return;
    }
    let at = self.0.scroll.scroll_y();
    kept.since_press = Some(at..at);
    drop(kept);
    set(&self.0.beside, BESIDE);
  }

  /// It is told before a wheel's turn moves anything.
  pub fn turns(&self, delta_y: f32) {
    self.goes_to(self.0.scroll.scroll_target().1 - delta_y);
  }

  pub fn takes_key(&self, event: &KeyboardEvent) -> bool {
    let scroll = &self.0.scroll;
    let page = scroll.viewport_height();
    let most = scroll.content_height() - page;
    if most <= 0.0 || event.ctrl || event.alt || event.meta {
      return false;
    }
    let at = scroll.scroll_y();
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
    scroll.set_scroll(0.0, to.clamp(0.0, most));
    true
  }

  fn goes_to(&self, y: f32) {
    let scroll = &self.0.scroll;
    let most = scroll.content_height() - scroll.viewport_height();
    let y = y.min(most).max(0.0);
    let beside = {
      let mut kept = self.lock();
      let Some(seen) = kept.since_press.take() else {
        return;
      };
      let seen = seen.start.min(y)..seen.end.max(y);
      let far = (y - seen.start).max(seen.end - y) + BESIDE;
      let is_near = far <= FARTHEST;
      kept.since_press = is_near.then_some(seen);
      let before = self.0.beside.get_untracked();
      let steps = std::iter::successors(Some(before), |beside| Some(beside * 2.0));
      let grown = steps.take_while(|_| is_near).find(|beside| *beside >= far);
      grown.unwrap_or(BESIDE)
    };
    set(&self.0.beside, beside);
  }

  fn lock(&self) -> MutexGuard<'_, Kept> {
    self.0.kept.lock().unwrap_or_else(PoisonError::into_inner)
  }
}
