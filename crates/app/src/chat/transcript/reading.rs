use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use lurq::app::ctx::Ctx;
use lurq::app::events::ScrollEvent;
use lurq::components::VirtualizedList;
use lurq::core::{ElementRef, Signal};
use simpleharness_ui::controls::scrolled::{NEAR, Scrolled, WheelWithin};
use simpleharness_ui::signals::set;

use crate::known::lock;
use crate::story::Key;

/// Within so much above the end of the view lies the button that leads to the end.
const BUTTON: f32 = 52.0;

#[derive(Clone)]
pub struct Reading(Arc<Inner>);

struct Inner {
  scrolled: Scrolled,
  is_away: Signal<bool>,
  seen: Signal<Option<u64>>,
  within: WheelWithin,
  turned: Mutex<Option<Turned>>,
  turns: Signal<u64>,
  kept: Mutex<Kept>,
}

struct Kept {
  heights: HashMap<Key, f32>,
  steps: HashMap<Key, (ElementRef, bool)>,
  moved: Option<Moved>,
  y: f32,
  is_at_end: bool,
  opened: Option<Opened>,
  folded: Option<Folded>,
}

#[derive(Clone, Copy)]
enum Turned {
  By(f32),
  /// A notch glides, and further ones add to where it is going.
  Glides(f32),
}

#[derive(Clone)]
struct Opened {
  step: ElementRef,
  height: f32,
}

struct Moved {
  step: ElementRef,
  was_at: f32,
  priority: (bool, bool),
}

struct Folded {
  what: ElementRef,
  ended_at: f32,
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
      seen: Signal::new(None),
      within: WheelWithin::default(),
      turned: Mutex::default(),
      turns: Signal::new(0),
      kept: Mutex::new(Kept {
        heights: HashMap::new(),
        steps: HashMap::new(),
        moved: None,
        y: 0.0,
        is_at_end: true,
        opened: None,
        folded: None,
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

  /// When the last answer had come that stood there while the person was at the end.
  pub fn seen(&self) -> &Signal<Option<u64>> {
    &self.0.seen
  }

  pub fn covered(&self) -> &Signal<f32> {
    &self.scrolled().covered
  }

  pub fn within(&self) -> &WheelWithin {
    &self.0.within
  }

  /// For what lies over the lines and not within them, which would not hear a wheel that turns there. Whether something in it
  /// scrolls instead is known only after this.
  pub fn hears_wheel(&self) -> impl Fn(ScrollEvent) + Send + Sync + 'static {
    let reading = self.clone();
    move |event: ScrollEvent| {
      if event.delta_y == 0.0 {
        return;
      }
      reading.0.within.turns();
      let mut turned = lock(&reading.0.turned);
      *turned = Some(match (*turned, event.notched) {
        (Some(Turned::By(by)), false) => Turned::By(by - event.delta_y),
        (_, false) => Turned::By(-event.delta_y),
        (Some(Turned::Glides(to)), true) => Turned::Glides(to - event.delta_y),
        (_, true) => Turned::Glides(reading.scrolled().scroll.scroll_target().1 - event.delta_y),
      });
      drop(turned);
      reading.0.turns.update(|turns| *turns += 1);
    }
  }

  /// In a render, for only there lurq lets something glide.
  pub fn goes_with_the_wheel(&self, ctx: &Ctx) {
    self.0.turns.get();
    let turned = lock(&self.0.turned).take();
    let scroll = &self.scrolled().scroll;
    match turned.filter(|_| !self.0.within.is_taken()) {
      Some(Turned::By(by)) => scroll.scroll_by(0.0, by),
      Some(Turned::Glides(to)) => ctx.scroll_state_to(scroll, 0.0, to),
      None => {}
    }
  }

  pub fn list<'c, T>(&self, ctx: &'c mut Ctx, lines: &Arc<Vec<T>>) -> VirtualizedList<'c, T> {
    self.scrolled().list(ctx, lines)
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
    let mut kept = self.lock();
    kept.opened = None;
    kept.steps.clear();
    kept.moved = None;
    self.scrolled().scroll.set_sticks_to_end(true);
  }

  /// What is opened at the end would push its own line away from under the pointer. So nothing moves then but what has to,
  /// for it to be seen. An output or a picture can come some time after it was opened, and is seen as well.
  pub fn opens(&self, step: &ElementRef) {
    let scroll = &self.scrolled().scroll;
    scroll.set_sticks_to_end(false);
    // lurq also stays where it was asked to go, until it is asked for something else.
    scroll.set_scroll_pending(0.0, scroll.scroll_y());
    let mut kept = self.lock();
    kept.y = scroll.scroll_y();
    kept.opened = Some(Opened {
      step: step.clone(),
      height: step.height(),
    });
  }

  /// For what is folded at its end: that stays where it was pressed, or all of it could be gone above the view.
  pub fn folds(&self, what: &ElementRef) {
    self.lock().folded = Some(Folded {
      what: what.clone(),
      ended_at: what.y() + what.height(),
    });
  }

  pub fn step(&self, key: Key, step: &ElementRef, nested: bool, open: bool) {
    if !matches!(key, Key::Entry(_)) {
      return;
    }
    let mut kept = self.lock();
    let Some((old, was_nested)) = kept.steps.insert(key, (step.clone(), nested)) else {
      return;
    };
    // Prefer the output being read, then a step already inside the group over the call that just joined it.
    let priority = (open, was_nested);
    if !nested || kept.moved.as_ref().is_some_and(|moved| moved.priority >= priority) {
      return;
    }
    let (view, was) = (self.scrolled().region.bounds(), old.bounds());
    if was.y < view.y + view.height - self.covered().get_untracked() && was.y + was.height > view.y {
      kept.moved = Some(Moved {
        step: step.clone(),
        was_at: was.y,
        priority,
      });
    }
  }

  fn keep_step_in_view(&self) -> bool {
    let mut kept = self.lock();
    kept.steps.retain(|_, (step, _)| step.is_attached());
    let Some(moved) = kept.moved.take() else { return false };
    if !moved.step.is_attached() {
      return false;
    }
    let by = moved.step.y() - moved.was_at;
    let scroll = &self.scrolled().scroll;
    if by != 0.0 {
      scroll.set_scroll(0.0, scroll.scroll_y() + by);
    }
    true
  }

  /// lurq itself does not stay at the end if all has fitted before.
  pub fn settle(&self) {
    let scroll = &self.scrolled().scroll;
    let has_revealed = self.follows_what_was_opened() | self.keep_step_in_view();
    self.keeps_the_end_of_what_was_folded();
    let (y, goes_to) = (scroll.scroll_y(), scroll.scroll_target().1);
    let left = scroll.content_height() - scroll.viewport_height() - y;
    let (is_at_end, is_left_behind) = {
      let mut kept = self.lock();
      let goes_up = goes_to.min(y) < kept.y - NEAR / 2.0;
      let is_left_behind = !has_revealed && kept.is_at_end && left > NEAR && !goes_up;
      kept.y = y;
      kept.is_at_end = left <= NEAR || is_left_behind;
      (kept.is_at_end, is_left_behind)
    };
    if is_left_behind {
      self.to_the_end();
    }
    set(&self.0.is_away, !is_at_end);
  }

  fn keeps_the_end_of_what_was_folded(&self) {
    let Some(Folded { what, ended_at }) = self.lock().folded.take() else {
      return;
    };
    let by = what.y() + what.height() - ended_at;
    if by < 0.0 {
      let scroll = &self.scrolled().scroll;
      scroll.set_scroll(0.0, scroll.scroll_y() + by);
    }
  }

  /// Until somebody scrolls or folds it again.
  fn follows_what_was_opened(&self) -> bool {
    let scroll = &self.scrolled().scroll;
    let mut kept = self.lock();
    let Some(Opened { step, height: was }) = kept.opened.clone() else {
      return false;
    };
    let height = step.height();
    let moved = |y: f32| (y - kept.y).abs() > NEAR / 2.0;
    let has_moved = moved(scroll.scroll_y()) || moved(scroll.scroll_target().1);
    if has_moved || height < was || !step.is_attached() {
      kept.opened = None;
      drop(kept);
      scroll.set_sticks_to_end(true);
      return false;
    }
    kept.opened = Some(Opened {
      step: step.clone(),
      height,
    });
    // A regrouped step already anchors the scroll. Revealing its taller parent would scroll twice.
    let has_grown = height > was && kept.moved.is_none();
    drop(kept);
    if has_grown {
      self.reveal(&step);
    }
    has_grown
  }

  fn reveal(&self, step: &ElementRef) {
    let Scrolled {
      scroll,
      region,
      covered,
    } = self.scrolled();
    let (step, view) = (step.bounds(), region.bounds());
    let below = step.y + step.height + BUTTON + covered.get_untracked() - view.y - view.height;
    let by = below.min(step.y - view.y);
    if by > 0.0 {
      scroll.set_scroll(0.0, scroll.scroll_y() + by);
    }
  }

  fn lock(&self) -> MutexGuard<'_, Kept> {
    lock(&self.0.kept)
  }
}
