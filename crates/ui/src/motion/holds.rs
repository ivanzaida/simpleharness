use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use lurq::app::ctx::Ctx;
use lurq::core::{ElementRect, ElementRef, RectObserver};
use lurq::layout::layout_kind::ScrollState;

use super::LONGEST;

const AS_GOOD_AS_THERE: f32 = 1.0;

/// What scrolls provides it. A button that folds what stands above it stays under the pointer with it, as far as there is
/// something to scroll.
#[derive(Clone)]
pub struct HoldsStill(Arc<dyn Fn(&ElementRef) + Send + Sync>);

struct Held {
  what: ElementRef,
  at: f32,
  y: f32,
  left: Duration,
  _watches: Option<RectObserver>,
}

impl HoldsStill {
  pub fn with(holds: impl Fn(&ElementRef) + Send + Sync + 'static) -> Self {
    Self(Arc::new(holds))
  }

  /// Only in `create`.
  pub(crate) fn in_scroll(ctx: &mut Ctx, scroll: &ScrollState) -> Self {
    let held = Arc::new(Mutex::new(None::<Held>));
    let frames = {
      let held = held.clone();
      ctx.on_frame(move |frame| {
        let mut now = lock(&held);
        let left = now.as_ref().map(|held| held.left.saturating_sub(frame.delta));
        match (&mut *now, left) {
          (Some(held), Some(left)) if !left.is_zero() => {
            held.left = left;
            true
          }
          _ => {
            let gone = now.take();
            drop(now);
            drop(gone);
            false
          }
        }
      })
    };
    frames.cancel();
    let scroll = scroll.clone();
    Self::with(move |what| {
      let watches = what.add_rect_observer_before_paint({
        let (held, scroll) = (Arc::downgrade(&held), scroll.clone());
        move |now| {
          if let Some(held) = held.upgrade() {
            goes_along(&mut lock(&held), &scroll, now);
          }
        }
      });
      let before = lock(&held).replace(Held {
        what: what.clone(),
        at: what.y(),
        y: scroll.scroll_y(),
        left: LONGEST,
        _watches: Some(watches),
      });
      drop(before);
      frames.start();
    })
  }

  pub fn holds(&self, what: &ElementRef) {
    (self.0)(what);
  }
}

fn goes_along(held: &mut Option<Held>, scroll: &ScrollState, now: ElementRect) {
  let Some(held) = held.as_mut().filter(|held| !held.left.is_zero()) else {
    return;
  };
  let y = scroll.scroll_y();
  let by = now.y - held.at;
  // What got shorter has lurq scroll back to its end, and that is no person.
  let is_at_end = y >= scroll.content_height() - scroll.viewport_height() - AS_GOOD_AS_THERE;
  let was_scrolled = (y - held.y).abs() > AS_GOOD_AS_THERE && by.abs() > AS_GOOD_AS_THERE && !is_at_end;
  let glides = (scroll.scroll_target().1 - y).abs() > AS_GOOD_AS_THERE;
  if was_scrolled || glides || !held.what.is_attached() {
    held.left = Duration::ZERO;
    return;
  }
  if by != 0.0 {
    scroll.set_scroll(scroll.scroll_x(), y + by);
  }
  held.y = scroll.scroll_y();
}

fn lock(held: &Mutex<Option<Held>>) -> MutexGuard<'_, Option<Held>> {
  held.lock().unwrap_or_else(PoisonError::into_inner)
}
