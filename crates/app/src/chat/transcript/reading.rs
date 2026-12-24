use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lurq::app::ctx::Ctx;
use lurq::components::VirtualizedList;
use lurq::core::{ElementRef, Signal};
use simpleharness_ui::controls::scrolled::{NEAR, Scrolled};
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Space;

use crate::story::Key;

#[derive(Clone)]
pub struct Reading(Arc<Inner>);

struct Inner {
  scrolled: Scrolled,
  is_away: Signal<bool>,
  kept: Mutex<Kept>,
}

struct Kept {
  heights: HashMap<Key, f32>,
  y: f32,
  is_at_end: bool,
  opens: Option<ElementRef>,
}

impl PartialEq for Reading {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

impl Default for Reading {
  fn default() -> Self {
    let scrolled = Scrolled::default();
    scrolled.scroll.set_sticks_to_end(true);
    scrolled.scroll.scroll_to_bottom_pending();
    Self(Arc::new(Inner {
      scrolled,
      is_away: Signal::new(false),
      kept: Mutex::new(Kept {
        heights: HashMap::new(),
        y: 0.0,
        is_at_end: true,
        opens: None,
      }),
    }))
  }
}

impl Reading {
  pub fn scrolled(&self) -> &Scrolled {
    &self.0.scrolled
  }

  pub fn is_away(&self) -> &Signal<bool> {
    &self.0.is_away
  }

  pub fn list<'c, T>(&self, ctx: &'c mut Ctx, lines: &Arc<Vec<T>>, new_at_end: f32) -> VirtualizedList<'c, T> {
    let scrolled = self.scrolled();
    let list = scrolled.list(ctx, lines);
    if !self.lock().is_at_end {
      return list;
    }
    list.overscan_px(scrolled.beside_once_at(scrolled.scroll.scroll_y() + new_at_end))
  }

  pub fn to_the_end(&self) {
    self.scrolled().scroll.scroll_to_bottom_pending();
  }

  pub fn measured(&self, line: Key, height: f32) {
    self.lock().heights.insert(line, height);
  }

  /// With another height than it had, a line that is not built yet would move all that stands below it.
  pub fn height(&self, line: Key) -> Option<f32> {
    self.lock().heights.get(&line).copied()
  }

  pub fn comes_back(&self) {
    self.lock().opens = None;
    self.scrolled().forgets();
    self.scrolled().scroll.set_sticks_to_end(true);
  }

  /// What is opened at the end would push its own line away from under the pointer. So nothing moves then but what has to,
  /// for it to be seen.
  pub fn opens(&self, step: &ElementRef) {
    let scroll = &self.scrolled().scroll;
    scroll.set_sticks_to_end(false);
    // lurq also stays where it was asked to go, until it is asked for something else.
    scroll.set_scroll_pending(0.0, scroll.scroll_y());
    self.lock().opens = Some(step.clone());
  }

  /// lurq itself does not stay at the end if all has fitted before.
  pub fn settle(&self) {
    self.scrolled().after_layout();
    let scroll = &self.scrolled().scroll;
    let opens = self.lock().opens.take();
    if let Some(step) = &opens {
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
    let Scrolled { scroll, region, .. } = self.scrolled();
    scroll.set_sticks_to_end(true);
    let (step, view) = (step.bounds(), region.bounds());
    let below = step.y + step.height + Space::Lg.px() - view.y - view.height;
    let by = below.min(step.y - view.y);
    if by > 0.0 {
      scroll.set_scroll(0.0, scroll.scroll_y() + by);
    }
  }

  fn lock(&self) -> MutexGuard<'_, Kept> {
    self.0.kept.lock().unwrap_or_else(PoisonError::into_inner)
  }
}
