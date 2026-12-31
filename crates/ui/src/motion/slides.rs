use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use lurq::animation::{Animation, Transition};
use lurq::app::ctx::{Ctx, FrameCallback};
use lurq::app::theme::Theme;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::transform::Transform2D;

use super::{GOES, OPENS, Pixels, STANDARD, STAYS, TAKES_A_PLACE, Way};

/// Several widths that go to their new ones in one and the same frame, each from where it is.
pub struct Slides<const N: usize> {
  sliding: Arc<Sliding<N>>,
  frames: FrameCallback,
}

struct Sliding<const N: usize> {
  ways: Mutex<[Way; N]>,
  places: Box<dyn Fn(Option<[f32; N]>) + Send + Sync>,
  pixels: Pixels,
  theme: Theme,
  ends: Signal<u32>,
}

impl<const N: usize> Slides<N> {
  /// `places` hears of each frame how wide they are, and nothing once all are as wide as they were built.
  pub fn of(ctx: &mut Ctx, places: impl Fn(Option<[f32; N]>) + Send + Sync + 'static) -> Self {
    let sliding = Arc::new(Sliding {
      ways: Mutex::new(std::array::from_fn(|_| Way::default())),
      places: Box::new(places),
      pixels: ctx
        .use_context::<Pixels>()
        .expect("the outermost component provides what is around the page"),
      theme: ctx.app_ref().theme().clone(),
      ends: Signal::new(0),
    });
    let frames = ctx.on_frame({
      let sliding = sliding.clone();
      move |frame| sliding.passes(frame.delta)
    });
    frames.cancel();
    Self { sliding, frames }
  }

  /// To be called in a `render`, which then asks whether they move.
  pub fn go(&self, goals: [f32; N], moves: bool) {
    let sliding = &self.sliding;
    let mut ways = sliding.ways();
    if !moves || sliding.theme.reduced_motion() {
      *ways = goals.map(|goal| Way {
        shown: goal,
        goal,
        leg: None,
      });
      drop(ways);
      (sliding.places)(None);
      return;
    }
    let mut has_begun = false;
    for (way, goal) in ways.iter_mut().zip(goals).filter(|(way, goal)| way.goal != *goal) {
      way.goes(goal, TAKES_A_PLACE);
      has_begun = true;
    }
    if has_begun {
      sliding.takes(ways);
      self.frames.start();
    }
  }

  /// Whoever calls this in `render` renders again once they have come to an end.
  pub fn are_moving(&self) -> bool {
    self.sliding.ends.get();
    self.sliding.ways().iter().any(|way| way.leg.is_some())
  }

  pub fn stop(&self) {
    let mut ways = self.sliding.ways();
    if ways.iter().all(|way| way.leg.is_none()) {
      return;
    }
    for way in ways.iter_mut() {
      (way.shown, way.leg) = (way.goal, None);
    }
    drop(ways);
    self.sliding.end();
  }
}

impl<const N: usize> Sliding<N> {
  fn ways(&self) -> MutexGuard<'_, [Way; N]> {
    self.ways.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn takes(&self, ways: MutexGuard<'_, [Way; N]>) {
    let now = std::array::from_fn(|at| self.pixels.whole(ways[at].shown));
    drop(ways);
    (self.places)(Some(now));
  }

  fn end(&self) {
    (self.places)(None);
    self.ends.update(|times| *times = times.wrapping_add(1));
  }

  fn passes(&self, time: Duration) -> bool {
    let mut ways = self.ways();
    if ways.iter().all(|way| way.leg.is_none()) {
      return false;
    }
    let is_still = self.theme.reduced_motion();
    for way in ways.iter_mut() {
      match is_still {
        true => (way.shown, way.leg) = (way.goal, None),
        false => way.passes(time),
      }
    }
    if ways.iter().any(|way| way.leg.is_some()) {
      self.takes(ways);
      return true;
    }
    drop(ways);
    self.end();
    false
  }
}

/// For what has a key and stands in a room with `presence`: it is drawn there until the room has closed over it.
pub fn stays_until_closed(ctx: &Ctx, what: Column) -> Column {
  stays(ctx, what, TAKES_A_PLACE)
}

/// As [`stays_until_closed`], in a room that [`slides_over`].
pub fn stays_until_faded(ctx: &Ctx, what: Column) -> Column {
  stays(ctx, what, GOES)
}

fn stays(ctx: &Ctx, what: Column, lasts: Duration) -> Column {
  match ctx.reduced_motion() {
    true => what,
    false => what.exit_animation(Animation::new(STAYS).duration(lasts)),
  }
}

/// It is always there, also with nothing in it, and comes from `from` to the right of its place.
pub fn slides_over(room: Column, from: f32, is_there: bool, moves: bool) -> Column {
  let room = room
    .presence()
    .opacity(if is_there { 1.0 } else { 0.0 })
    .transform(Transform2D::translate(if is_there { 0.0 } else { from }, 0.0));
  if !moves {
    return room;
  }
  let lasts = if is_there { OPENS } else { GOES };
  room
    .transition(Transition::opacity().duration(lasts).easing(STANDARD))
    .transition(Transition::transform().duration(lasts).easing(STANDARD))
}
