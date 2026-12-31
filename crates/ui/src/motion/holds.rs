use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use lurq::app::ctx::Ctx;
use lurq::core::{ElementRect, ElementRef, RectObserver, Signal};
use lurq::layout::layout_kind::ScrollState;

use super::LONGEST;

const AS_GOOD_AS_THERE: f32 = 1.0;

type Holds = dyn Fn(&ElementRef, Turns) + Send + Sync;

#[derive(Clone)]
pub struct HoldsStill {
  holds: Arc<Holds>,
  corrected: Signal<u32>,
}

#[derive(Clone, Copy)]
enum Turns {
  Folds,
  Opens { first_new_at: f32 },
}

struct Held {
  what: ElementRef,
  at: f32,
  y: f32,
  farthest: f32,
  left: Duration,
  _watches: Option<RectObserver>,
}

impl HoldsStill {
  /// For a view in which what one reads stays where it is when something opens below it.
  pub fn with(folds: impl Fn(&ElementRef) + Send + Sync + 'static) -> Self {
    Self {
      holds: Arc::new(move |what, turns| {
        if matches!(turns, Turns::Folds) {
          folds(what);
        }
      }),
      corrected: Signal::new(0),
    }
  }

  /// Only in `create`, and its render calls [`Self::is_followed`].
  pub(crate) fn in_scroll(ctx: &mut Ctx, scroll: &ScrollState, view: ElementRef) -> Self {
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
    let (scroll, corrected) = (scroll.clone(), Signal::new(0_u32));
    let tells = corrected.clone();
    let holds = move |what: &ElementRef, turns: Turns| {
      let watches = what.add_rect_observer_before_paint({
        let (held, scroll, corrected) = (Arc::downgrade(&held), scroll.clone(), tells.clone());
        move |now| {
          let has_scrolled = held
            .upgrade()
            .is_some_and(|held| goes_along(&mut lock(&held), &scroll, now));
          if has_scrolled {
            corrected.update(|times| *times = times.wrapping_add(1));
          }
        }
      });
      let y = scroll.scroll_y();
      let before = lock(&held).replace(Held {
        what: what.clone(),
        at: what.y(),
        y,
        farthest: match turns {
          Turns::Folds => f32::INFINITY,
          Turns::Opens { first_new_at } => y + (first_new_at - view.y()).max(0.0),
        },
        left: LONGEST,
        _watches: Some(watches),
      });
      drop(before);
      frames.start();
    };
    Self {
      holds: Arc::new(holds),
      corrected,
    }
  }

  /// lurq lays a frame out again before it paints it only if a component has changed, and not for a scroll alone.
  pub(crate) fn is_followed(&self) {
    self.corrected.get();
  }

  pub fn folds(&self, what: &ElementRef) {
    (self.holds)(what, Turns::Folds);
  }

  /// Not farther than to where the first of the new rows, now at `first_new_at` in the window, would leave the view.
  pub fn opens(&self, what: &ElementRef, first_new_at: f32) {
    (self.holds)(what, Turns::Opens { first_new_at });
  }
}

fn goes_along(held: &mut Option<Held>, scroll: &ScrollState, now: ElementRect) -> bool {
  let Some(held) = held.as_mut().filter(|held| !held.left.is_zero()) else {
    return false;
  };
  let y = scroll.scroll_y();
  let by = now.y - held.at;
  // What got shorter has lurq scroll back to its end, and that is no person.
  let is_at_end = y >= scroll.content_height() - scroll.viewport_height() - AS_GOOD_AS_THERE;
  let was_scrolled = (y - held.y).abs() > AS_GOOD_AS_THERE && by.abs() > AS_GOOD_AS_THERE && !is_at_end;
  let glides = (scroll.scroll_target().1 - y).abs() > AS_GOOD_AS_THERE;
  if was_scrolled || glides || !held.what.is_attached() {
    held.left = Duration::ZERO;
    return false;
  }
  if by != 0.0 {
    scroll.set_scroll(scroll.scroll_x(), (y + by).min(held.farthest));
  }
  held.y = scroll.scroll_y();
  held.y != y
}

fn lock(held: &Mutex<Option<Held>>) -> MutexGuard<'_, Option<Held>> {
  held.lock().unwrap_or_else(PoisonError::into_inner)
}
