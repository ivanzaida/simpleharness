use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FrameCallback};
use lurq::components::Column;
use lurq::core::{ElementRef, Ref, Signal};
use lurq::node::Element;
use simpleharness_ui::motion::LONGEST;

#[derive(Clone, Copy, Default)]
pub enum Goes {
  #[default]
  IntoView,
  ToTheTop,
}

#[derive(Clone, Default)]
pub struct Followed {
  /// If there is no room for all of them, the last one is seen.
  pub places: Vec<ElementRef>,
  pub goes: Goes,
  pub times: usize,
}

impl PartialEq for Followed {
  fn eq(&self, other: &Self) -> bool {
    self.times == other.times
  }
}

/// While rows open there is not yet as much to scroll as in the end, so the view goes along with them.
pub struct Follows {
  followed: Ref<usize>,
  /// `None` once they have opened.
  passed: Arc<Mutex<Option<Duration>>>,
  moved: Signal<u32>,
  went_along: Ref<u32>,
  frames: FrameCallback,
}

impl Component for Follows {
  type Props = Followed;

  fn create(ctx: &mut Ctx) -> Self {
    let (passed, moved) = (Arc::new(Mutex::new(None)), ctx.signal(0_u32));
    let (passes, moves) = (passed.clone(), moved.clone());
    let frames = ctx.on_frame(move |frame| {
      let mut passed = passes.lock().unwrap_or_else(PoisonError::into_inner);
      *passed = passed
        .map(|passed| passed + frame.delta)
        .filter(|passed| *passed < LONGEST);
      moves.update(|times| *times = times.wrapping_add(1));
      passed.is_some()
    });
    frames.cancel();
    Self {
      followed: Ref::new(0),
      passed,
      moved,
      went_along: Ref::new(0),
      frames,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let moved = self.moved.get();
    let Followed { places, goes, times } = ctx.props::<Followed>().clone();
    let begins = self.followed.get() != times;
    self.followed.set(times);
    // Also in the last frame, for a slow one can be the only one in which they open.
    let goes_along = self.went_along.get() != moved;
    self.went_along.set(moved);
    if begins && !ctx.reduced_motion() {
      *self.passed.lock().unwrap_or_else(PoisonError::into_inner) = Some(Duration::ZERO);
      self.frames.start();
    }
    if begins || goes_along {
      for place in &places {
        match goes {
          Goes::IntoView => ctx.scroll_into_view(place),
          Goes::ToTheTop => ctx.scroll_into_view_start(place),
        }
      }
    }
    Column::new()
  }
}
