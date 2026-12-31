use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::ctx::{Ctx, FrameCallback};
use lurq::core::Signal;

use super::LONGEST;
use super::veil::Fade;

/// For what comes and goes in its place, and turns round from as bright as it is.
pub struct Appears {
  fade: Arc<Mutex<Fade>>,
  moved: Signal<u32>,
  frames: FrameCallback,
}

impl Appears {
  /// Only in `create`. What `is_there` from the beginning does not fade in.
  pub fn of(ctx: &mut Ctx, is_there: bool) -> Self {
    let fade = Arc::new(Mutex::new(Fade::at(if is_there { 1.0 } else { 0.0 })));
    let moved = Signal::new(0_u32);
    let frames = ctx.on_frame({
      let (fade, moved) = (fade.clone(), moved.clone());
      move |frame| {
        let mut fade = fade.lock().unwrap_or_else(PoisonError::into_inner);
        fade.passes(frame.delta);
        let goes_on = !fade.is_over();
        drop(fade);
        moved.update(|times| *times = times.wrapping_add(1));
        goes_on
      }
    });
    frames.cancel();
    Self { fade, moved, frames }
  }

  /// In a render, which comes again for each frame on the way. None once it is gone.
  pub fn seen(&self, ctx: &Ctx, is_there: bool) -> Option<f32> {
    self.moved.get();
    let mut fade = self.fade.lock().unwrap_or_else(PoisonError::into_inner);
    fade.goes(if is_there { 1.0 } else { 0.0 });
    if ctx.reduced_motion() {
      fade.passes(LONGEST);
    }
    if !fade.is_over() {
      self.frames.start();
    }
    (is_there || !fade.is_over()).then(|| fade.seen())
  }
}
