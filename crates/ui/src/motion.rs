mod appears;
mod come_and_go;
mod holds;
mod slides;
mod veil;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use lurq::animation::{Animation, AnimationFillMode, Easing, Keyframes, KeyframesId, Transition};
use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FrameCallback};
use lurq::app::theme::{MotionDuration, MotionEasing, Theme, ThemeDefinition};
use lurq::app::window::WindowHandle;
use lurq::components::{Column, Row, Stack, Text};
use lurq::core::{ElementRect, ElementRef, ElementRefMut, RectObserver, Signal};
use lurq::layout::{Alignment, StackAlignment};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::node::transform::Transform2D;

pub use self::appears::Appears;
pub use self::come_and_go::{ComeAndGo, come_and_go};
pub use self::holds::HoldsStill;
pub use self::slides::{DrawnUntil, Slides, slides_over};
pub(crate) use self::veil::{Behind, Veils, before_the_dark, dark};
use crate::signals::set;

const ALL: Dimension = Dimension::Pct(100.0);

pub const GOES: Duration = Duration::from_millis(100);
pub const LINE_GROWS: Duration = Duration::from_millis(120);
pub const PASSES_OVER: Duration = Duration::from_millis(120);
pub const FOLDS: Duration = Duration::from_millis(140);
pub const OPENS: Duration = Duration::from_millis(160);
pub const TAKES_A_PLACE: Duration = Duration::from_millis(200);
pub const LONGEST: Duration = Duration::from_millis(240);
pub const TO_THE_END: Duration = Duration::from_millis(300);
const CONTENT_COMES_AFTER: Duration = Duration::from_millis(40);
const LARGE_COMES_WITHIN: Duration = Duration::from_millis(150);
const LARGE_COMES_AFTER: Duration = Duration::from_millis(50);
/// lurq takes a row without a height for one that it has not measured yet, and moves the view by what it expects of it.
pub const LEAST: f32 = 1.0;
const COMES_BEHIND: Duration = Duration::from_millis(80);

/// Not the way of something to its place, but signs of an agent that go on by themselves.
pub(crate) const DOTS_HOP: Duration = Duration::from_millis(1200);
pub(crate) const AFTER_THE_DOT_BEFORE: Duration = Duration::from_millis(160);
pub(crate) const RINGS_LAST: Duration = Duration::from_millis(500);

pub const STANDARD: Easing = Easing::CubicBezier {
  x1: 0.2,
  y1: 0.0,
  x2: 0.0,
  y2: 1.0,
};
pub const EXIT: Easing = Easing::CubicBezier {
  x1: 0.3,
  y1: 0.0,
  x2: 1.0,
  y2: 1.0,
};

const STAYS: KeyframesId = KeyframesId::new(7);
const COMES_FROM: u16 = 100;
const GOES_FROM: u16 = 200;
const STEPS_OF_SEEN: u8 = 20;
const AS_GOOD_AS_GONE: f32 = 0.001;

pub(crate) fn at_once() -> MotionDuration {
  MotionDuration::extra("at-once")
}

pub(crate) fn look(look: &mut ThemeDefinition) {
  look.durations.set(at_once(), Duration::ZERO);
  look.durations.set(MotionDuration::Fast, GOES);
  look.durations.set(MotionDuration::Base, OPENS);
  look.durations.set(MotionDuration::Slow, LONGEST);
  look.easings.set(MotionEasing::Standard, STANDARD);
  look.easings.set(MotionEasing::Exit, EXIT);
}

/// lurq keeps what has gone only as long as an animation of its own lasts, and the room around it fades instead.
pub(crate) fn keyframes() -> impl Iterator<Item = Keyframes> {
  let between = |id, from: f32, to: f32| {
    let begins = Keyframes::new(id).frame(0.0, move |frame| {
      frame.opacity(from);
    });
    begins.frame(1.0, move |frame| {
      frame.opacity(to);
    })
  };
  let fades = (0..=STEPS_OF_SEEN).flat_map(move |step| {
    let seen = f32::from(step) / f32::from(STEPS_OF_SEEN);
    [
      between(from_seen(COMES_FROM, seen), seen, 1.0),
      between(from_seen(GOES_FROM, seen), seen, 0.0),
    ]
  });
  [between(STAYS, 1.0, 1.0)].into_iter().chain(fades)
}

/// lurq begins no transition in the first frame of a row of a list, but an animation.
fn from_seen(first: u16, seen: f32) -> KeyframesId {
  let step = (seen * f32::from(STEPS_OF_SEEN)).round() as u16;
  KeyframesId::new(first + step)
}

fn faded(passed: Duration, lasts: Duration) -> f32 {
  STANDARD.evaluate((passed.as_secs_f64() / lasts.as_secs_f64()).min(1.0)) as f32
}

#[derive(Default)]
pub struct WayToTheEnd {
  passed: Duration,
}

impl WayToTheEnd {
  /// Which part of what is left now is still left after `time`, so that an end that moves meanwhile is reached in time. None
  /// once it is there.
  pub fn passes(&mut self, time: Duration) -> Option<f32> {
    let left = |passed| 1.0 - faded(passed, TO_THE_END);
    let before = left(self.passed).max(AS_GOOD_AS_GONE);
    self.passed += time;
    (self.passed < TO_THE_END).then(|| (left(self.passed) / before).min(1.0))
  }
}

pub(crate) fn fades() -> Transition {
  Transition::opacity().duration(OPENS).easing(STANDARD)
}

pub(crate) fn frame_comes(column: Column, moves: bool) -> Column {
  match moves {
    true => column.transition(Transition::border_color().duration(FOLDS).easing(STANDARD)),
    false => column,
  }
}

struct Passing {
  from: f32,
  passed: Duration,
}

impl Passing {
  fn seen(&self) -> f32 {
    self.from + (1.0 - self.from) * faded(self.passed, PASSES_OVER)
  }
}

pub(crate) struct PassesOver {
  now: Arc<Mutex<Passing>>,
  frames: FrameCallback,
}

impl PassesOver {
  pub fn of(ctx: &mut Ctx) -> Self {
    let now = Arc::new(Mutex::new(Passing {
      from: 1.0,
      passed: Duration::ZERO,
    }));
    let passing = now.clone();
    let frames = ctx.on_frame(move |frame| {
      let mut now = passing.lock().unwrap_or_else(PoisonError::into_inner);
      now.passed += frame.delta;
      now.passed < PASSES_OVER
    });
    frames.cancel();
    Self { now, frames }
  }

  /// How bright the next words begin: as those that they come in place of, if these were still on their way.
  pub fn begins(&self) -> f32 {
    let mut now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
    let seen = now.seen();
    let from = if seen < 1.0 { seen } else { 0.0 };
    *now = Passing {
      from,
      passed: Duration::ZERO,
    };
    drop(now);
    self.frames.start();
    from
  }
}

pub(crate) fn passes_over(ctx: &Ctx, text: Text, words: &str, from: Option<f32>) -> Text {
  let text = text.key(format!("words:{words}"));
  // An animation is drawn once from its beginning also with less motion, and the words would be gone for a frame.
  let Some(from) = from.filter(|_| !ctx.reduced_motion()) else {
    return text;
  };
  text.animation(
    Animation::new(from_seen(COMES_FROM, from))
      .duration(PASSES_OVER)
      .easing(STANDARD),
  )
}

pub(crate) fn turned(points_right: impl Into<Element>, is_open: bool, moves: bool) -> Row {
  let turned = if is_open { 90.0 } else { 0.0 };
  let row = Row::new()
    .key("chevron")
    .flex_shrink(0.0)
    .transform(Transform2D::rotate_deg(turned));
  let row = match moves {
    true => row.transition(Transition::transform().duration(OPENS).easing(STANDARD)),
    false => row,
  };
  row.child(points_right)
}

/// A part of a pixel would have all that stands after it tremble.
pub(crate) fn whole_pixels(window: &WindowHandle, long: f32) -> f32 {
  let scale = window.info().scale_factor.max(f32::EPSILON);
  (long * scale).round() / scale
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Leg {
  from: f32,
  passed: Duration,
  lasts: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct WindowSize {
  scale: f32,
  high: f32,
}

impl Leg {
  fn part_gone(&self) -> f32 {
    faded(self.passed, self.lasts)
  }
}

#[derive(Debug, Default)]
struct Way {
  shown: f32,
  goal: f32,
  leg: Option<Leg>,
  begun_in: Option<WindowSize>,
}

impl Way {
  fn goes(&mut self, goal: f32, lasts: Duration) {
    self.goal = goal;
    self.leg = Some(Leg {
      from: self.shown,
      passed: Duration::ZERO,
      lasts,
    });
  }

  /// As if it had gone to there from the beginning, so that it arrives when it would have.
  fn goes_on_to(&mut self, goal: f32) {
    let Some(leg) = &mut self.leg else { return };
    let left = 1.0 - leg.part_gone();
    if left > AS_GOOD_AS_GONE {
      leg.from = goal + (self.shown - goal) / left;
    }
    self.goal = goal;
  }

  fn passes(&mut self, time: Duration) {
    let Some(leg) = &mut self.leg else { return };
    leg.passed += time;
    self.shown = leg.from + (self.goal - leg.from) * leg.part_gone();
    // lurq has a view whose end is a pixel away go there, and back in the next frame.
    let is_as_good_as_gone = !leg.passed.is_zero() && self.goal == 0.0 && self.shown.abs() <= 1.0;
    if leg.passed >= leg.lasts || is_as_good_as_gone {
      self.shown = self.goal;
      self.leg = None;
    }
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
  High,
  Wide,
}

struct Moved {
  room: ElementRefMut,
  side: Side,
  window: WindowHandle,
  theme: Theme,
  way: Mutex<Way>,
  /// What cuts off what is in it has to be drawn anew at the beginning and at the end, and not in between.
  redraws: Signal<u32>,
}

impl Moved {
  fn of(ctx: &mut Ctx, side: Side) -> Arc<Self> {
    let room = ElementRefMut::new();
    // Only a frame in which something is observed is laid out once more before it is seen. Else what scrolls along with this
    // would come a frame later, and tremble.
    room.observe_rect_before_paint(|_| {});
    Arc::new(Self {
      room,
      side,
      window: ctx
        .use_context::<WindowHandle>()
        .expect("the outermost component provides what is around the page"),
      theme: ctx.app_ref().theme().clone(),
      way: Mutex::default(),
      redraws: ctx.signal(0),
    })
  }

  fn way(&self) -> MutexGuard<'_, Way> {
    self.way.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn moves(&self) -> bool {
    self.way().leg.is_some()
  }

  fn is_still(&self) -> bool {
    self.theme.reduced_motion()
  }

  fn window_size(&self) -> WindowSize {
    let window = self.window.info();
    WindowSize {
      scale: window.scale_factor,
      high: window.logical_height(),
    }
  }

  fn most_that_is_seen(&self) -> f32 {
    self.window.info().logical_height()
  }

  fn is_in_view(&self) -> bool {
    let at = self.room.bounds();
    self.room.is_attached() && at.y <= self.most_that_is_seen() && at.y + at.height >= 0.0
  }

  fn takes(&self, long: f32) {
    let long = Some(Dimension::Px(whole_pixels(&self.window, long)));
    match self.side {
      Side::High => self.room.set_size(None, long),
      Side::Wide => self.room.set_size(long, None),
    }
  }

  fn begins(&self, from: f32, goal: f32, lasts: Duration) {
    self.begins_no_lower_than(0.0, from, goal, lasts);
  }

  fn begins_no_lower_than(&self, least: f32, from: f32, goal: f32, lasts: Duration) {
    let mut way = self.way();
    if way.leg.is_none() {
      way.shown = from;
    }
    way.shown = way.shown.max(least.min(goal));
    way.goes(goal, lasts);
    way.begun_in = Some(self.window_size());
    let shown = way.shown;
    drop(way);
    self.takes(shown);
  }

  fn is_higher_by(&self, more: f32) {
    let mut way = self.way();
    let way = &mut *way;
    let Some(leg) = way.leg.as_mut().filter(|_| more != 0.0) else {
      return;
    };
    leg.from += more;
    way.goal += more;
    way.shown = (way.shown + more).max(LEAST);
    let shown = way.shown;
    self.takes(shown);
  }

  fn is_there(&self) {
    self.way().leg = None;
    self.room.set_size(None, None);
  }

  fn passes(&self, time: Duration, goal: Option<f32>) -> bool {
    let mut way = self.way();
    if way.leg.is_none() {
      return false;
    }
    let is_resized = way.begun_in != Some(self.window_size());
    let Some(goal) = goal.filter(|_| !self.is_still() && !is_resized) else {
      drop(way);
      self.ends();
      return false;
    };
    if goal != way.goal {
      way.goes_on_to(goal);
    }
    way.passes(time);
    let (goes_on, shown) = (way.leg.is_some(), way.shown);
    drop(way);
    match goes_on {
      true => self.takes(shown),
      false => self.ends(),
    }
    goes_on
  }

  fn ends(&self) {
    self.is_there();
    self.redraws.update(|times| *times = times.wrapping_add(1));
  }
}

fn frames(ctx: &mut Ctx, moved: &Arc<Moved>, goal: impl Fn() -> Option<f32> + Send + 'static) -> FrameCallback {
  let moved = moved.clone();
  let frames = ctx.on_frame(move |frame| moved.passes(frame.delta, goal()));
  frames.cancel();
  frames
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shown {
  pub high: f32,
  pub seen: f32,
}

impl Shown {
  pub fn whole(high: f32) -> Self {
    Self { high, seen: 1.0 }
  }
}

#[derive(Clone)]
pub struct ShownNow(Arc<Mutex<Shown>>);

impl PartialEq for ShownNow {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

impl ShownNow {
  pub fn from(shown: Shown) -> Self {
    Self(Arc::new(Mutex::new(shown)))
  }

  pub fn get(&self) -> Shown {
    *self.lock()
  }

  fn lock(&self) -> MutexGuard<'_, Shown> {
    self.0.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Folding {
  pub seen: f32,
  /// Nothing once it is folded.
  pub left: Duration,
}

impl Folding {
  const OPEN: Self = Self { seen: 1.0, left: OPENS };
}

#[derive(Clone, Default)]
pub struct FoldingNow(Arc<Mutex<Folding>>);

impl PartialEq for FoldingNow {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

impl FoldingNow {
  pub fn get(&self) -> Folding {
    *self.0.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn is(&self, now: Folding) {
    *self.0.lock().unwrap_or_else(PoisonError::into_inner) = now;
  }
}

#[derive(Clone, PartialEq)]
pub struct FoldsWithin {
  pub lasts: Duration,
  pub now: FoldingNow,
}

/// It is there at once where it comes together with what it stands in, and has to be drawn with nothing `inside` as well.
pub fn unfolds(id: &str, inside: Option<Element>) -> Unfolds {
  Unfolds {
    id: id.into(),
    shown: Unfolded::default(),
    first: Vec::new(),
    inside,
  }
}

#[must_use = "it is an element once it is put into one"]
pub struct Unfolds {
  id: Arc<str>,
  shown: Unfolded,
  first: Vec<Element>,
  inside: Option<Element>,
}

#[derive(Clone, Default, PartialEq)]
struct Unfolded {
  first: usize,
  above: f32,
  lasts: Option<Duration>,
  is_still: bool,
  comes: Option<Shown>,
  shows_its_end: bool,
  moves_unseen: bool,
  now: Option<ShownNow>,
  folds: Option<FoldsWithin>,
  comes_only_in_view: bool,
}

impl Unfolds {
  /// For what stands above the view, and moves what is in it.
  pub fn moves_unseen(mut self) -> Self {
    self.shown.moves_unseen = true;
    self
  }

  /// The rows that are there always. One that goes from them to those `inside`, or back, stays the same one.
  pub fn below(mut self, first: Vec<Element>) -> Self {
    self.shown.first = first.len();
    self.first = first;
    self
  }

  pub fn above(mut self, above: f32) -> Self {
    self.shown.above = above;
    self
  }

  pub fn within(mut self, lasts: Option<Duration>) -> Self {
    self.shown.lasts = lasts;
    self
  }

  pub fn moves(mut self, moves: bool) -> Self {
    self.shown.is_still = !moves;
    self
  }

  pub fn comes(mut self, from: Option<Shown>) -> Self {
    self.shown.comes = from;
    self
  }

  fn comes_only_in_view(mut self) -> Self {
    self.shown.comes_only_in_view = true;
    self
  }

  /// Heard only where it [`Self::comes`].
  pub fn shows_its_end(mut self, shows_its_end: bool) -> Self {
    self.shown.shows_its_end = shows_its_end;
    self
  }

  /// Only how bright it is, for several can open side by side and none knows how high all are.
  pub fn tells(mut self, now: Option<ShownNow>) -> Self {
    self.shown.now = now;
    self
  }

  /// No longer than [`OPENS`], for its content stays that long.
  pub fn folds_within(mut self, folds: Option<FoldsWithin>) -> Self {
    self.shown.folds = folds;
    self
  }
}

struct Turning {
  from: f32,
  /// `None` while it opens.
  folds_within: Option<Duration>,
  passed: Duration,
}

struct Turns {
  turning: Arc<Mutex<Turning>>,
  now: FoldingNow,
  frames: FrameCallback,
}

impl Turns {
  fn of(ctx: &mut Ctx, now: FoldingNow) -> Self {
    let turning = Arc::new(Mutex::new(Turning {
      from: 0.0,
      folds_within: None,
      passed: Duration::ZERO,
    }));
    let (turns, tells) = (turning.clone(), now.clone());
    let frames = ctx.on_frame(move |frame| {
      let mut turning = turns.lock().unwrap_or_else(PoisonError::into_inner);
      turning.passed += frame.delta;
      let (from, passed) = (turning.from, turning.passed);
      match turning.folds_within {
        Some(lasts) => {
          let left = lasts.saturating_sub(passed);
          let seen = from * (1.0 - faded(passed, GOES));
          tells.is(Folding { seen, left });
          !left.is_zero()
        }
        None => {
          let part = faded(passed.saturating_sub(CONTENT_COMES_AFTER), PASSES_OVER);
          let seen = from + (1.0 - from) * part;
          tells.is(Folding { seen, ..Folding::OPEN });
          part < 1.0
        }
      }
    });
    frames.cancel();
    Self { turning, now, frames }
  }

  fn begins(&self, folds_within: Option<Duration>) {
    let seen = self.now.get().seen;
    *self.turning.lock().unwrap_or_else(PoisonError::into_inner) = Turning {
      from: seen,
      folds_within,
      passed: Duration::ZERO,
    };
    let left = folds_within.unwrap_or(OPENS);
    self.now.is(Folding { seen, left });
    self.frames.start();
  }

  fn is_there(&self, is_open: bool) {
    self.frames.cancel();
    self.now.is(if is_open { Folding::OPEN } else { Folding::default() });
  }
}

impl From<Unfolds> for Element {
  fn from(unfolds: Unfolds) -> Self {
    let inside = unfolds.first.into_iter().chain(unfolds.inside).collect();
    Element::component_with::<Unfolding>(unfolds.shown, inside).key(unfolds.id)
  }
}

struct Unfolding {
  moved: Arc<Moved>,
  frames: FrameCallback,
  inside: ElementRef,
  is_open: Arc<Mutex<Option<bool>>>,
  comes: Option<Shown>,
  now: Option<ShownNow>,
  folds_from: Mutex<Option<f32>>,
  has_folded: AtomicBool,
  can_fade: AtomicBool,
  is_out_of_view: Arc<AtomicBool>,
  held_at_its_end: Option<ElementRefMut>,
  tells: Option<Turns>,
}

impl Component for Unfolding {
  type Props = Unfolded;

  fn create(ctx: &mut Ctx) -> Self {
    let (moved, inside) = (Moved::of(ctx, Side::High), ElementRef::new());
    let is_open = Arc::new(Mutex::new(None));
    let shown = ctx.props::<Unfolded>().clone();
    let comes = shown.comes.filter(|_| !moved.is_still());
    let held_at_its_end = (comes.is_some() && shown.shows_its_end).then(ElementRefMut::new);
    if let Some(held) = held_at_its_end.clone() {
      // In a room that is less high it would be cut off to that, and end there.
      inside.observe_rect_before_paint(move |now| held.set_size(None, Some(Dimension::Px(now.height))));
    }
    let only_in_view = shown.comes_only_in_view;
    let is_out_of_view = Arc::new(AtomicBool::new(false));
    let now = shown.now.or(comes.map(ShownNow::from));
    if let Some(now) = now.clone() {
      now.lock().seen = comes.map_or(1.0, |from| from.seen);
      if let Some(from) = comes {
        let mut passed = Duration::ZERO;
        let is_out_of_view = is_out_of_view.clone();
        ctx.on_frame(move |frame| {
          passed += frame.delta;
          if is_out_of_view.load(Ordering::Relaxed) {
            now.lock().seen = 1.0;
            return false;
          }
          let part = faded(passed.saturating_sub(CONTENT_COMES_AFTER), PASSES_OVER);
          now.lock().seen = from.seen + (1.0 - from.seen) * part;
          part < 1.0
        });
      }
    }
    let frames = {
      let (of, inside, is_open) = (moved.clone(), inside.clone(), is_open.clone());
      let is_out_of_view = is_out_of_view.clone();
      let wide = Mutex::new(None);
      frames(ctx, &moved, move || {
        let is_open = *is_open.lock().unwrap_or_else(PoisonError::into_inner);
        let mut wide = wide.lock().unwrap_or_else(PoisonError::into_inner);
        let (now, is_new) = (of.room.width(), of.way().leg.is_some_and(|leg| leg.passed.is_zero()));
        // Where it is, is known only once it was laid out.
        if only_in_view && of.room.is_attached() && !of.is_in_view() {
          is_out_of_view.store(true, Ordering::Relaxed);
          return None;
        }
        if wide.replace(now).is_some_and(|before| before != now && !is_new) {
          return None;
        }
        Some(match is_open {
          Some(true) => inside.height().min(of.most_that_is_seen()),
          _ => 0.0,
        })
      })
    };
    Self {
      moved,
      frames,
      inside,
      is_open,
      comes,
      now,
      folds_from: Mutex::default(),
      has_folded: AtomicBool::new(false),
      can_fade: AtomicBool::new(true),
      is_out_of_view,
      held_at_its_end,
      tells: shown.folds.map(|folds| Turns::of(ctx, folds.now)),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let &Unfolded {
      first,
      above,
      lasts: within,
      is_still,
      moves_unseen,
      ..
    } = ctx.props::<Unfolded>();
    let folds_within = ctx.props::<Unfolded>().folds.as_ref().map(|folds| folds.lasts);
    let is_still = is_still || ctx.reduced_motion();
    let mut rows = ctx.children().to_vec();
    let inside = rows.split_off(first);
    let is_open = !inside.is_empty();
    let was_open = self
      .is_open
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .replace(is_open);
    let turns = match was_open {
      Some(was_open) => was_open != is_open && !is_still && (moves_unseen || self.moved.is_in_view()),
      None => self.comes.is_some() && is_open,
    };
    if turns || was_open.is_some_and(|was_open| was_open != is_open) {
      self.is_out_of_view.store(!turns, Ordering::Relaxed);
    }
    let is_out_of_view = self.is_out_of_view.load(Ordering::Relaxed);
    let is_cut_short = is_open && was_open == Some(true) && is_still && self.moved.moves();
    let could_fade = self.can_fade.swap(!is_cut_short, Ordering::Relaxed);
    if turns {
      let from = match (is_open, was_open) {
        (true, None) => self.comes.unwrap_or_default().high,
        (true, _) => 0.0,
        (false, _) => self.moved.room.height(),
      };
      if !is_open && !self.has_folded.swap(true, Ordering::Relaxed) {
        let seen = self.comes.and(self.now.as_ref()).map(|now| now.get().seen);
        *self.folds_from() = seen.filter(|seen| *seen < 1.0);
      }
      if !is_open && !could_fade {
        *self.folds_from() = Some(1.0);
      }
      let folds = folds_within.or(within).unwrap_or(FOLDS);
      let lasts = if is_open { within.unwrap_or(OPENS) } else { folds };
      self.moved.begins(from.min(self.moved.most_that_is_seen()), 0.0, lasts);
      self.frames.start();
      if let Some(tells) = &self.tells {
        tells.begins((!is_open).then_some(folds));
      }
    } else if was_open != Some(is_open) || is_still && self.moved.moves() {
      self.moved.is_there();
      if let Some(tells) = &self.tells {
        tells.is_there(is_open);
      }
    }
    let room = Column::new().width(ALL).opacity(if is_open { 1.0 } else { 0.0 });
    let room = match self.held_at_its_end {
      Some(_) => room,
      None => room.ref_element(self.moved.room.clone()),
    };
    let room = if is_open { room } else { room.height(0.0) };
    let room = match is_open && !self.moved.moves() {
      true => room.overflow_visible(),
      false => room.clip(),
    };
    let fades = match is_open {
      true => {
        let left = within.unwrap_or(OPENS).saturating_sub(CONTENT_COMES_AFTER);
        fades().duration(PASSES_OVER.min(left)).delay(CONTENT_COMES_AFTER)
      }
      false => fades().duration(GOES),
    };
    // lurq fades only from what a transition was there for before, but ends one on its way only without any.
    let room = if is_cut_short {
      room
    } else if is_still || is_out_of_view {
      room.transition(fades.duration(Duration::ZERO).delay(Duration::ZERO))
    } else {
      room.presence().transition(fades)
    };
    if is_open {
      *self.folds_from() = None;
    }
    let room = match *self.folds_from() {
      Some(seen) if !is_still => {
        let fades = Animation::new(from_seen(GOES_FROM, seen))
          .duration(GOES)
          .easing(STANDARD);
        room.animation(fades.fill_mode(AnimationFillMode::Forwards))
      }
      _ => room,
    };
    let comes = self
      .comes
      .filter(|_| !is_out_of_view && !self.has_folded.load(Ordering::Relaxed));
    let inside = is_open.then(|| {
      let mut held = Column::new()
        .key("inside")
        .width(ALL)
        .flex_shrink(0.0)
        .overflow_visible()
        .padding_top(above)
        .ref_element(self.inside.clone())
        .with_children(inside);
      // One that is there at once can still fold later, and lurq asks what was drawn before how that leaves.
      if !ctx.reduced_motion() {
        let stays = if folds_within.is_some() { OPENS } else { FOLDS };
        held = held.exit_animation(Animation::new(STAYS).duration(stays));
      }
      if let Some(from) = comes {
        let comes = Animation::new(from_seen(COMES_FROM, from.seen))
          .duration(PASSES_OVER)
          .easing(STANDARD);
        held = held.animation(comes.delay(CONTENT_COMES_AFTER).fill_mode(AnimationFillMode::Backwards));
      }
      match &self.held_at_its_end {
        Some(at_its_end) => Element::from(
          Stack::new()
            .key("at-its-end")
            .width(ALL)
            .flex_shrink(0.0)
            .ref_element(self.moved.room.clone())
            .stack_align(StackAlignment::BottomStart)
            .child(Column::new().width(ALL).ref_element(at_its_end.clone()).child(held)),
        ),
        None => held.into(),
      }
    });
    let room = room.with_children(inside);
    match first {
      0 => room,
      _ => Column::new()
        .width(ALL)
        .overflow_visible()
        .with_children(rows)
        .child(room.key("room")),
    }
  }
}

impl Unfolding {
  fn folds_from(&self) -> MutexGuard<'_, Option<f32>> {
    self.folds_from.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

pub fn grows(id: &str, inside: impl Into<Element>) -> Grows {
  Grows {
    id: id.into(),
    grown: Grown {
      lasts: LINE_GROWS,
      moves: true,
      only_comes: false,
      comes: None,
      fades: false,
      around: 0.0,
      behind: None,
      now: None,
    },
    inside: inside.into(),
  }
}

#[must_use = "it is an element once it is put into one"]
pub struct Grows {
  id: Arc<str>,
  grown: Grown,
  inside: Element,
}

#[derive(Clone, PartialEq)]
struct Grown {
  lasts: Duration,
  moves: bool,
  only_comes: bool,
  comes: Option<u64>,
  fades: bool,
  around: f32,
  behind: Option<StillToCome>,
  now: Option<ShownNow>,
}

#[derive(Clone, Copy, PartialEq)]
struct StillToCome {
  line: f32,
  apart: f32,
}

impl StillToCome {
  /// A line can have a distance above it, but two of them are more than one.
  fn most(self, grows_by: f32) -> f32 {
    if grows_by <= self.line + self.apart {
      grows_by.max(self.line)
    } else {
      self.line
    }
  }
}

impl Grows {
  pub fn within(mut self, lasts: Duration) -> Self {
    self.grown.lasts = lasts;
    self
  }

  pub fn moves(mut self, moves: bool) -> Self {
    self.grown.moves = moves;
    self
  }

  pub fn comes(mut self, number: Option<u64>) -> Self {
    self.grown.comes = number;
    self
  }

  pub fn only_comes(mut self) -> Self {
    self.grown.only_comes = true;
    self
  }

  pub fn fades(mut self, fades: bool) -> Self {
    self.grown.fades = fades;
    self
  }

  /// How much of its height is distance to what stands around it. With another one it is as high as that says at once.
  pub fn around(mut self, around: f32) -> Self {
    self.grown.around = around;
    self
  }

  /// However fast it grows, no more than its last `line` is still to be uncovered, with the distance `apart` above that.
  pub fn at_most_behind(mut self, line: f32, apart: f32) -> Self {
    self.grown.behind = Some(StillToCome { line, apart });
    self
  }

  pub fn tells(mut self, now: Option<ShownNow>) -> Self {
    self.grown.now = now;
    self
  }
}

impl From<Grows> for Element {
  fn from(grows: Grows) -> Self {
    Element::component_with::<Growing>(grows.grown, vec![grows.inside]).key(grows.id)
  }
}

struct Growing {
  moved: Arc<Moved>,
  frames: FrameCallback,
  inside: ElementRef,
  grown: Arc<Mutex<Grown>>,
  came: Mutex<Option<u64>>,
  fades_from_the_first: bool,
}

impl Component for Growing {
  type Props = Grown;

  fn create(ctx: &mut Ctx) -> Self {
    let (moved, inside) = (Moved::of(ctx, Side::High), ElementRef::new());
    let first = ctx.props::<Grown>().clone();
    let fades_from_the_first = first.fades && first.comes.is_some() && first.moves && !moved.is_still();
    if let Some(now) = first.now.clone() {
      now.lock().seen = if fades_from_the_first { 0.0 } else { 1.0 };
      if fades_from_the_first {
        let mut passed = Duration::ZERO;
        ctx.on_frame(move |frame| {
          passed += frame.delta;
          let seen = faded(passed.saturating_sub(LARGE_COMES_AFTER), LARGE_COMES_WITHIN);
          now.lock().seen = seen;
          seen < 1.0
        });
      }
    }
    let grown = Arc::new(Mutex::new(first));
    let frames = {
      let of = moved.clone();
      frames(ctx, &moved, move || Some(of.way().goal))
    };
    let measured = Mutex::new(None::<(ElementRect, f32, f32)>);
    inside.observe_rect_before_paint({
      let (moved, grown, frames) = (moved.clone(), grown.clone(), frames.clone());
      move |now| {
        let grown = grown.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let mut measured = measured.lock().unwrap_or_else(PoisonError::into_inner);
        let window = moved.most_that_is_seen();
        let before = measured.replace((now, grown.around, window));
        drop(measured);
        let has_moved = moved.moves();
        if before.is_none() && !has_moved {
          return;
        }
        let window_before = before.map_or(window, |(_, _, window)| window);
        let before = before.map_or((now.width, 0.0), |(before, around, _)| {
          let more = grown.around - around;
          moved.is_higher_by(more);
          (before.width, before.height + more)
        });
        let is_as_wide = before.0 == now.width && window_before == window;
        if is_as_wide && before.1 == now.height {
          return;
        }
        let is_in_view = has_moved || !grown.only_comes && moved.is_in_view();
        let moves = is_as_wide && grown.moves && !moved.is_still() && is_in_view;
        if moves {
          let most_behind = grown.behind.map(|behind| behind.most(now.height - before.1));
          let least = most_behind.map_or(0.0, |most| now.height - most);
          moved.begins_no_lower_than(least, before.1, now.height, grown.lasts);
          frames.start();
        } else {
          moved.is_there();
        }
        if moves != has_moved {
          moved.redraws.update(|times| *times = times.wrapping_add(1));
        }
      }
    });
    Self {
      moved,
      frames,
      inside,
      grown,
      came: Mutex::default(),
      fades_from_the_first,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let grown = ctx.props::<Grown>().clone();
    let (moves, comes, lasts) = (grown.moves && !self.moved.is_still(), grown.comes, grown.lasts);
    *self.grown.lock().unwrap_or_else(PoisonError::into_inner) = grown;
    let mut came = self.came.lock().unwrap_or_else(PoisonError::into_inner);
    if comes.is_some() && *came != comes {
      *came = comes;
      if moves {
        self.moved.is_there();
        self.moved.begins(LEAST, self.inside.height().max(LEAST), lasts);
        self.frames.start();
      }
    } else if !moves && self.moved.moves() {
      self.moved.is_there();
    }
    let inside = ctx.children().to_vec();
    let room = Column::new().width(ALL).ref_element(self.moved.room.clone());
    let room = match self.moved.moves() {
      true => room.clip(),
      false => room.overflow_visible(),
    };
    let held = Column::new()
      .width(ALL)
      .flex_shrink(0.0)
      .overflow_visible()
      .ref_element(self.inside.clone())
      .with_children(inside);
    room.child(match self.fades_from_the_first {
      true => held.animation(
        Animation::new(from_seen(COMES_FROM, 0.0))
          .duration(LARGE_COMES_WITHIN)
          .delay(LARGE_COMES_AFTER)
          .easing(STANDARD)
          .fill_mode(AnimationFillMode::Backwards),
      ),
      false => held,
    })
  }
}

pub fn room_above(id: &str, high: f32) -> Distance {
  room(id, Side::High, high)
}

pub fn room_beside(id: &str, wide: f32) -> Distance {
  room(id, Side::Wide, wide)
}

fn room(id: &str, side: Side, long: f32) -> Distance {
  Distance {
    id: id.into(),
    room: RoomProps {
      side,
      long,
      moves: true,
    },
  }
}

#[must_use = "it is an element once it is put into one"]
pub struct Distance {
  id: Arc<str>,
  room: RoomProps,
}

impl Distance {
  pub fn moves(mut self, moves: bool) -> Self {
    self.room.moves = moves;
    self
  }
}

impl From<Distance> for Element {
  fn from(distance: Distance) -> Self {
    Element::component_keyed::<Room>(distance.id, distance.room)
  }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct RoomProps {
  side: Side,
  long: f32,
  moves: bool,
}

struct Room {
  moved: Arc<Moved>,
  frames: FrameCallback,
  long: Mutex<Option<f32>>,
}

impl Component for Room {
  type Props = RoomProps;

  fn create(ctx: &mut Ctx) -> Self {
    let moved = Moved::of(ctx, ctx.props::<RoomProps>().side);
    let frames = {
      let of = moved.clone();
      frames(ctx, &moved, move || Some(of.way().goal))
    };
    Self {
      moved,
      frames,
      long: Mutex::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let RoomProps { side, long, moves } = *ctx.props::<RoomProps>();
    let is_still = !moves || ctx.reduced_motion();
    let before = self.long.lock().unwrap_or_else(PoisonError::into_inner).replace(long);
    let changes = before.is_some_and(|before| before != long);
    if changes || is_still && self.moved.moves() {
      let before = before.unwrap_or(long);
      if is_still || !self.moved.is_in_view() {
        self.moved.is_there();
      } else {
        let lasts = if long > before { OPENS } else { FOLDS };
        self.moved.begins(before, long, lasts);
        self.frames.start();
      }
    }
    let room = Column::new().flex_shrink(0.0).ref_element(self.moved.room.clone());
    match side {
      Side::High => room.width(ALL).height(long),
      Side::Wide => room.width(long),
    }
  }
}

pub fn folds_away(
  id: &str,
  from: Shown,
  inside: impl Into<Element>,
  on_gone: Arc<dyn Fn() + Send + Sync>,
) -> FoldsAway {
  FoldsAway {
    id: id.into(),
    folds: Folds {
      from,
      lasts: FOLDS,
      shows_its_end: false,
      now: ShownNow::from(from),
      on_gone,
    },
    inside: inside.into(),
  }
}

#[must_use = "it is an element once it is put into one"]
pub struct FoldsAway {
  id: Arc<str>,
  folds: Folds,
  inside: Element,
}

impl FoldsAway {
  pub fn within(mut self, lasts: Duration) -> Self {
    self.folds.lasts = lasts;
    self
  }

  pub fn shows_its_end(mut self, shows_its_end: bool) -> Self {
    self.folds.shows_its_end = shows_its_end;
    self
  }

  pub fn tells(mut self, now: &ShownNow) -> Self {
    self.folds.now = now.clone();
    self
  }
}

impl From<FoldsAway> for Element {
  fn from(folds: FoldsAway) -> Self {
    Element::component_with::<Leaving>(folds.folds, vec![folds.inside]).key(folds.id)
  }
}

#[derive(Clone)]
struct Folds {
  from: Shown,
  lasts: Duration,
  shows_its_end: bool,
  now: ShownNow,
  on_gone: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for Folds {
  fn eq(&self, other: &Self) -> bool {
    (self.from, self.lasts, self.shows_its_end) == (other.from, other.lasts, other.shows_its_end)
      && Arc::ptr_eq(&self.on_gone, &other.on_gone)
  }
}

struct Leaving {
  moved: Arc<Moved>,
  held: ElementRefMut,
  inside: ElementRef,
}

impl Component for Leaving {
  type Props = Folds;

  fn create(ctx: &mut Ctx) -> Self {
    let (moved, folds) = (Moved::of(ctx, Side::High), ctx.props::<Folds>().clone());
    moved.begins(folds.from.high.min(moved.most_that_is_seen()), 0.0, folds.lasts);
    let (held, inside) = (ElementRefMut::new(), ElementRef::new());
    let (of, holds, measured) = (moved.clone(), held.clone(), inside.clone());
    let (mut passed, mut has_folded) = (Duration::ZERO, false);
    let (fades_within, mut wide) = (folds.lasts.min(GOES), None);
    ctx.on_frame(move |frame| {
      // In a room that is less high it would be cut off to that, and end there.
      holds.set_size(None, Some(Dimension::Px(measured.height())));
      let now = Some(of.room.width()).filter(|wide| *wide > 0.0);
      let is_as_wide = wide.is_none() || wide == now;
      wide = now;
      let goes_on = of.passes(frame.delta, is_as_wide.then_some(0.0));
      passed += frame.delta;
      *folds.now.lock() = Shown {
        high: if goes_on { of.way().shown } else { 0.0 },
        seen: folds.from.seen * (1.0 - faded(passed, fades_within)),
      };
      // It stays for one frame without a height. A frame out of which it went would not be laid out once more, see `Moved::of`.
      if !goes_on && (has_folded || of.is_still()) {
        (folds.on_gone)();
        return false;
      }
      has_folded = !goes_on;
      true
    });
    Self { moved, held, inside }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (folds, inside) = (ctx.props::<Folds>().clone(), ctx.children().to_vec());
    let fades = Animation::new(from_seen(GOES_FROM, folds.from.seen))
      .duration(folds.lasts.min(GOES))
      .easing(STANDARD)
      .fill_mode(AnimationFillMode::Forwards);
    Stack::new()
      .width(ALL)
      .height(0.0)
      .ref_element(self.moved.room.clone())
      .stack_align(match folds.shows_its_end {
        true => StackAlignment::BottomStart,
        false => StackAlignment::TopStart,
      })
      .clip()
      .inert(true)
      .child(
        Column::new().width(ALL).ref_element(self.held.clone()).child(
          Column::new()
            .width(ALL)
            .flex_shrink(0.0)
            .ref_element(self.inside.clone())
            .animation(fades)
            .with_children(inside),
        ),
      )
  }
}

pub fn fades_in_place(id: &str, inside: impl Into<Element>) -> Element {
  Element::component_with::<FadingInPlace>((), vec![inside.into()]).key(id)
}

struct FadingInPlace {
  is_gone: Signal<bool>,
}

impl Component for FadingInPlace {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let is_gone = ctx.signal(ctx.reduced_motion());
    if !is_gone.get_untracked() {
      let (is_gone, mut passed) = (is_gone.clone(), Duration::ZERO);
      ctx.on_frame(move |frame| {
        passed += frame.delta;
        if passed >= PASSES_OVER {
          set(&is_gone, true);
        }
        passed < PASSES_OVER
      });
    }
    Self { is_gone }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let room = Column::new().width(ALL).height(0.0).overflow_visible().inert(true);
    if self.is_gone.get() || ctx.reduced_motion() {
      return room;
    }
    let fades = Animation::new(from_seen(GOES_FROM, 1.0))
      .duration(PASSES_OVER)
      .easing(STANDARD)
      .fill_mode(AnimationFillMode::Forwards);
    room.child(
      Column::new()
        .width(ALL)
        .flex_shrink(0.0)
        .animation(fades)
        .with_children(ctx.children().to_vec()),
    )
  }
}

/// `by` is how far from here it was, and is heard once for each number of `times` but 0.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shift {
  pub times: u64,
  pub by: f32,
}

/// What is `inside` is taken anew only with another `version` or `shift`.
pub fn takes_a_place(id: &str, shift: Shift, version: u64, room: &ElementRef, inside: impl Into<Element>) -> Element {
  let place = Place {
    shift,
    version,
    room: room.clone(),
    inside: inside.into(),
  };
  Element::component_keyed::<Placed>(id, place)
}

#[derive(Clone)]
struct Place {
  shift: Shift,
  version: u64,
  room: ElementRef,
  inside: Element,
}

impl PartialEq for Place {
  fn eq(&self, other: &Self) -> bool {
    (self.shift, self.version) == (other.shift, other.version)
  }
}

struct Placed {
  way: Arc<Mutex<Way>>,
  frames: FrameCallback,
  heard: Mutex<u64>,
  window: WindowHandle,
}

impl Component for Placed {
  type Props = Place;

  fn create(ctx: &mut Ctx) -> Self {
    let (way, redraws) = (Arc::new(Mutex::<Way>::default()), ctx.signal(0_u32));
    let theme = ctx.app_ref().theme().clone();
    let frames = {
      let way = way.clone();
      ctx.on_frame(move |frame| {
        let mut way = way.lock().unwrap_or_else(PoisonError::into_inner);
        match theme.reduced_motion() {
          true => *way = Way::default(),
          false => way.passes(frame.delta),
        }
        let goes_on = way.leg.is_some();
        drop(way);
        redraws.update(|times| *times = times.wrapping_add(1));
        goes_on
      })
    };
    frames.cancel();
    Self {
      way,
      frames,
      heard: Mutex::default(),
      window: ctx
        .use_context::<WindowHandle>()
        .expect("the outermost component provides what is around the page"),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Place {
      shift, room, inside, ..
    } = ctx.props::<Place>().clone();
    let Shift { times, by } = shift;
    let mut way = self.way.lock().unwrap_or_else(PoisonError::into_inner);
    let mut heard = self.heard.lock().unwrap_or_else(PoisonError::into_inner);
    if times != 0 && std::mem::replace(&mut *heard, times) != times && by != 0.0 && !ctx.reduced_motion() {
      way.shown += by;
      way.goes(0.0, TAKES_A_PLACE);
      self.frames.start();
    }
    Column::new()
      .width(ALL)
      .overflow_visible()
      .ref_element(room)
      .offset(0.0, whole_pixels(&self.window, way.shown))
      .child(inside)
  }
}

#[derive(Clone, Copy)]
struct Fade {
  times: u64,
  from: f32,
  comes: bool,
  passed: Duration,
}

impl Fade {
  fn seen(&self) -> f32 {
    match self.comes {
      true => self.from + (1.0 - self.from) * faded(self.passed.saturating_sub(CONTENT_COMES_AFTER), PASSES_OVER),
      false => self.from * (1.0 - faded(self.passed, GOES)),
    }
  }

  fn is_over(&self) -> bool {
    self.passed
      >= if self.comes {
        CONTENT_COMES_AFTER + PASSES_OVER
      } else {
        GOES
      }
  }
}

pub struct Fades {
  now: Arc<Mutex<Fade>>,
  frames: FrameCallback,
  theme: Theme,
}

impl Fades {
  pub fn of(ctx: &mut Ctx) -> Self {
    let now = Arc::new(Mutex::new(Fade {
      times: 0,
      from: 1.0,
      comes: true,
      passed: CONTENT_COMES_AFTER + PASSES_OVER,
    }));
    let passing = now.clone();
    let frames = ctx.on_frame(move |frame| {
      let mut now = passing.lock().unwrap_or_else(PoisonError::into_inner);
      now.passed += frame.delta;
      !now.is_over()
    });
    frames.cancel();
    let theme = ctx.app_ref().theme().clone();
    Self { now, frames, theme }
  }

  pub fn is_over(&self) -> bool {
    self.now.lock().unwrap_or_else(PoisonError::into_inner).is_over()
  }

  /// It `goes_on` from as bright as it is if the rows are the same as before.
  pub fn turns(&self, comes: bool, goes_on: bool) {
    let mut now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
    let from = match goes_on {
      true => now.seen(),
      false if comes => 0.0,
      false => 1.0,
    };
    *now = Fade {
      times: now.times + 1,
      from,
      comes,
      passed: if self.theme.reduced_motion() {
        LONGEST
      } else {
        Duration::ZERO
      },
    };
    if now.is_over() {
      self.frames.cancel();
    } else {
      self.frames.start();
    }
  }

  pub(crate) fn on(&self, rows: Column) -> Column {
    let Fade { times, from, comes, .. } = *self.now.lock().unwrap_or_else(PoisonError::into_inner);
    // An animation begins with its element, so another one takes another element.
    let rows = rows.key(format!("fades:{times}")).inert(!comes);
    if times == 0 || self.theme.reduced_motion() {
      return rows;
    }
    rows.animation(match comes {
      true => Animation::new(from_seen(COMES_FROM, from))
        .duration(PASSES_OVER)
        .easing(STANDARD)
        .delay(CONTENT_COMES_AFTER)
        .fill_mode(AnimationFillMode::Backwards),
      false => Animation::new(from_seen(GOES_FROM, from))
        .duration(GOES)
        .easing(STANDARD)
        .fill_mode(AnimationFillMode::Forwards),
    })
  }
}

/// What is `inside` has to stay whole until `on_there`, also where it is cut off to be less high. It goes to `high` each time that
/// `times` is another one, or without one to all that is in it, and is else as high as that.
pub fn reaches(
  id: &str,
  times: u64,
  high: impl Into<Option<f32>>,
  inside: impl Into<Element>,
  on_there: Arc<dyn Fn() + Send + Sync>,
) -> Element {
  let reach = Reach {
    times,
    high: high.into(),
    on_there,
  };
  Element::component_with::<Reaching>(reach, vec![inside.into()]).key(id)
}

#[derive(Clone)]
struct Reach {
  times: u64,
  high: Option<f32>,
  on_there: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for Reach {
  fn eq(&self, other: &Self) -> bool {
    (self.times, self.high) == (other.times, other.high) && Arc::ptr_eq(&self.on_there, &other.on_there)
  }
}

struct Reaching {
  moved: Arc<Moved>,
  frames: FrameCallback,
  inside: ElementRef,
  times: Mutex<Option<u64>>,
  goal: Arc<Mutex<Option<Goal>>>,
}

#[derive(Clone, Copy)]
enum Goal {
  High(f32),
  AllInside { most: f32 },
}

impl Goal {
  fn high(self, inside: &ElementRef) -> f32 {
    match self {
      Self::High(high) => high,
      Self::AllInside { most } => inside.height().min(most),
    }
  }
}

impl Component for Reaching {
  type Props = Reach;

  fn create(ctx: &mut Ctx) -> Self {
    let (moved, goal) = (Moved::of(ctx, Side::High), Arc::new(Mutex::new(None::<Goal>)));
    let inside = ElementRef::new();
    let on_there = ctx.props::<Reach>().on_there.clone();
    let frames = {
      let (moved, goal, inside) = (moved.clone(), goal.clone(), inside.clone());
      let mut wide = None;
      ctx.on_frame(move |frame| {
        let (now, is_new) = (
          moved.room.width(),
          moved.way().leg.is_some_and(|leg| leg.passed.is_zero()),
        );
        let is_as_wide = wide.replace(now).is_none_or(|before| before == now || is_new);
        let goal = *goal.lock().unwrap_or_else(PoisonError::into_inner);
        let goal = goal.filter(|_| is_as_wide).map(|goal| goal.high(&inside));
        let goes_on = moved.passes(frame.delta, goal);
        if !goes_on {
          on_there();
        }
        goes_on
      })
    };
    frames.cancel();
    Self {
      moved,
      frames,
      inside,
      times: Mutex::default(),
      goal,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Reach { times, high, .. } = *ctx.props::<Reach>();
    let before = self.times.lock().unwrap_or_else(PoisonError::into_inner).replace(times);
    let mut goal = self.goal.lock().unwrap_or_else(PoisonError::into_inner);
    if before.is_some_and(|before| before != times) {
      let (now, most) = (self.moved.room.height(), self.moved.most_that_is_seen());
      let is_still = ctx.reduced_motion() || !self.moved.is_in_view();
      let to = match high {
        Some(high) => Goal::High(high.min(now + most)),
        None => Goal::AllInside { most: now + most },
      };
      *goal = (!is_still).then_some(to);
      match high {
        Some(high) => {
          let from = if is_still { high } else { now.min(high + most) };
          self.moved.is_there();
          let lasts = if high > now { OPENS } else { FOLDS };
          self.moved.begins(from, high.min(now + most), lasts);
        }
        // How high all of it is, is known only once it is laid out.
        None if !is_still => self.moved.begins(now, now, OPENS),
        None => self.moved.is_there(),
      }
      self.frames.start();
    } else if let (Some(goal), Some(high)) = (&mut *goal, high) {
      *goal = Goal::High(high.min(self.moved.room.height() + self.moved.most_that_is_seen()));
    }
    let room = Column::new().width(ALL).ref_element(self.moved.room.clone());
    let room = match self.moved.moves() {
      true => room.clip(),
      false => room.overflow_visible(),
    };
    room.child(
      Column::new()
        .width(ALL)
        .flex_shrink(0.0)
        .overflow_visible()
        .ref_element(self.inside.clone())
        .with_children(ctx.children().to_vec()),
    )
  }
}

/// `mark` is what stood at `from` on the screen, on another page: `inside` may begin above it.
pub fn glides(id: &str, from: (f32, f32), mark: &ElementRef, inside: impl Into<Element>) -> Element {
  let glides = Glides {
    from,
    mark: mark.clone(),
  };
  Element::component_with::<Gliding>(glides, vec![inside.into()]).key(id)
}

#[derive(Clone)]
struct Glides {
  from: (f32, f32),
  mark: ElementRef,
}

impl PartialEq for Glides {
  fn eq(&self, other: &Self) -> bool {
    self.from == other.from
  }
}

struct Gliding {
  away: Signal<(f32, f32)>,
  _watches: RectObserver,
}

#[derive(Default)]
struct Glided {
  from: (f32, f32),
  passed: Duration,
}

impl Component for Gliding {
  type Props = Glides;

  fn create(ctx: &mut Ctx) -> Self {
    let Glides { from, mark } = ctx.props::<Glides>().clone();
    let (away, theme) = (ctx.signal((0.0, 0.0)), ctx.app_ref().theme().clone());
    let glided = Arc::new(Mutex::new(Glided::default()));
    let watches = {
      let (away, glided, theme) = (away.clone(), glided.clone(), theme.clone());
      mark.add_rect_observer_before_paint(move |now| {
        let mut glided = glided.lock().unwrap_or_else(PoisonError::into_inner);
        if glided.passed.is_zero() && !theme.reduced_motion() {
          glided.from = (from.0 - now.x, from.1 - now.y);
          set(&away, glided.from);
        }
      })
    };
    ctx.on_frame({
      let away = away.clone();
      move |frame| {
        let mut glided = glided.lock().unwrap_or_else(PoisonError::into_inner);
        glided.passed += frame.delta;
        let goes_on = glided.passed < LONGEST && !theme.reduced_motion();
        let left = if goes_on {
          1.0 - faded(glided.passed, LONGEST)
        } else {
          0.0
        };
        set(&away, (glided.from.0 * left, glided.from.1 * left));
        goes_on
      }
    });
    Self {
      away,
      _watches: watches,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (right, down) = self.away.get();
    Column::new()
      .width(ALL)
      .flex_shrink(1.0)
      .align_items(Alignment::Center)
      .transform(Transform2D::translate(right, down))
      .with_children(ctx.children().to_vec())
  }
}

pub fn comes_behind(ctx: &Ctx, column: Column) -> Column {
  if ctx.reduced_motion() {
    return column;
  }
  let comes = Animation::new(from_seen(COMES_FROM, 0.0)).duration(OPENS);
  column.animation(
    comes
      .easing(STANDARD)
      .delay(COMES_BEHIND)
      .fill_mode(AnimationFillMode::Backwards),
  )
}

pub fn fades_away(id: &str, at: ElementRect, inside: impl Into<Element>) -> Element {
  Element::component_with::<FadingAway>(FadesAway(at), vec![inside.into()]).key(id)
}

#[derive(Clone, PartialEq)]
struct FadesAway(ElementRect);

struct FadingAway {
  is_gone: Signal<bool>,
}

impl Component for FadingAway {
  type Props = FadesAway;

  fn create(ctx: &mut Ctx) -> Self {
    let is_gone = ctx.signal(ctx.reduced_motion());
    let mut passed = Duration::ZERO;
    ctx.on_frame({
      let is_gone = is_gone.clone();
      move |frame| {
        passed += frame.delta;
        if passed >= GOES {
          set(&is_gone, true);
        }
        passed < GOES
      }
    });
    Self { is_gone }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let FadesAway(at) = *ctx.props::<FadesAway>();
    let column = Column::new().absolute_position(at.x, at.y);
    if self.is_gone.get() {
      return column;
    }
    let goes = Animation::new(from_seen(GOES_FROM, 1.0)).duration(GOES);
    column
      .width(at.width)
      .pointer_events_none()
      .animation(goes.easing(STANDARD).fill_mode(AnimationFillMode::Forwards))
      .with_children(ctx.children().to_vec())
  }
}

#[derive(Clone)]
pub(crate) struct Stood {
  taken: Signal<u64>,
  heard: Arc<AtomicU64>,
  measured: Arc<Mutex<Option<(ElementRect, f32)>>>,
}

impl Stood {
  pub fn new(taken: Signal<u64>) -> Self {
    Self {
      heard: Arc::new(AtomicU64::new(taken.get_untracked())),
      taken,
      measured: Arc::default(),
    }
  }
}

pub(crate) struct Lowers {
  moved: Arc<Moved>,
  content: ElementRef,
}

impl Lowers {
  /// With each other number in `taken` the next change of the height alone may move, and only if it gets lower by more than `line`.
  pub fn of(ctx: &mut Ctx, stood: Stood, line: f32) -> Self {
    let (moved, content) = (Moved::of(ctx, Side::High), ElementRef::new());
    let frames = {
      let of = moved.clone();
      frames(ctx, &moved, move || Some(of.way().goal))
    };
    content.observe_rect_before_paint({
      let moved = moved.clone();
      move |now| {
        let window = moved.most_that_is_seen();
        let before = stood
          .measured
          .lock()
          .unwrap_or_else(PoisonError::into_inner)
          .replace((now, window));
        let Some((before, window_before)) = before else { return };
        let less = before.height - now.height;
        let taken = stood.taken.get_untracked();
        let is_taken = less != 0.0 && stood.heard.swap(taken, Ordering::Relaxed) != taken;
        if before.width != now.width || window_before != window {
          return moved.is_there();
        }
        let has_moved = moved.moves();
        let grows_into_it = has_moved && less < 0.0;
        if !(grows_into_it || is_taken && less > line + 0.5) {
          return;
        }
        let left = if has_moved { moved.way().shown + less } else { less };
        moved.is_there();
        if left > 0.0 && !moved.is_still() {
          moved.begins(left, 0.0, OPENS);
          frames.start();
        }
      }
    });
    Self { moved, content }
  }

  pub fn holds(&self, content: Column) -> [Column; 2] {
    let room = Column::new()
      .width(ALL)
      .height(0.0)
      .flex_shrink(0.0)
      .ref_element(self.moved.room.clone());
    [content.ref_element(self.content.clone()), room]
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::screen::{Backstage, Screen};

  #[derive(Clone)]
  struct Now(Signal<String>);

  impl PartialEq for Now {
    fn eq(&self, _: &Self) -> bool {
      true
    }
  }

  struct Says {
    said: Mutex<String>,
    passes_over: PassesOver,
  }

  impl Component for Says {
    type Props = Now;

    fn create(ctx: &mut Ctx) -> Self {
      Self {
        said: Mutex::new(ctx.props::<Now>().0.get_untracked()),
        passes_over: PassesOver::of(ctx),
      }
    }

    fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
      let says = ctx.props::<Now>().0.get();
      let before = std::mem::replace(&mut *self.said.lock().unwrap(), says.clone());
      let from = (before != says).then(|| self.passes_over.begins());
      Row::new().child(passes_over(ctx, Text::new(&says), &says, from))
    }
  }

  // In the line at work the dots move for ever, and hide whether the words still ask for frames.
  #[test]
  fn motion_of_words_draws_no_frame_once_it_is_over() {
    const SECOND: Duration = Duration::from_secs(1);
    let (backstage, now) = (Arc::new(Backstage::new()), Signal::new("Thinking".to_owned()));
    let mut screen = Screen::new(&backstage, (400, 100));
    screen.show::<Says>(Now(now.clone()));
    screen.settle();
    screen.hold_still();
    screen.draws_in(SECOND);
    assert_eq!(screen.draws_in(SECOND), 0, "nothing was said");
    for (words, is_interrupted) in [("Writing", false), ("Runs the tests", true), ("Thinking", false)] {
      now.set(words.to_owned());
      if is_interrupted {
        assert!(screen.draws_in(PASSES_OVER / 2) > 0, "{words}");
        continue;
      }
      assert!(screen.draws_in(SECOND) > 4, "{words}");
      assert_eq!(screen.draws_in(SECOND), 0, "{words}");
    }
  }
}
