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
  pub place: ElementRef,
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
      frames,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    self.moved.get();
    let Followed { place, goes, times } = ctx.props::<Followed>().clone();
    let begins = self.followed.get() != times;
    self.followed.set(times);
    let mut passed = self.passed.lock().unwrap_or_else(PoisonError::into_inner);
    if begins && !ctx.reduced_motion() {
      *passed = Some(Duration::ZERO);
      self.frames.start();
    }
    if begins || passed.is_some() {
      match goes {
        Goes::IntoView => ctx.scroll_into_view(&place),
        Goes::ToTheTop => ctx.scroll_into_view_start(&place),
      }
    }
    Column::new()
  }
}
