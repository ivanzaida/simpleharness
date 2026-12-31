use std::mem;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use lurq::animation::{Animation, AnimationFillMode};
use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FrameCallback};
use lurq::components::{Column, Stack};
use lurq::core::Signal;
use lurq::node::{Element, HitTestBehavior};

use super::{ALL, GOES, GOES_FROM, LINE_GROWS, faded, from_seen};
use crate::theme::Shade;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Fade {
  from: f32,
  goal: f32,
  passed: Duration,
}

impl Fade {
  pub fn at(seen: f32) -> Self {
    Self {
      from: seen,
      goal: seen,
      passed: LINE_GROWS,
    }
  }

  pub fn passes(&mut self, time: Duration) {
    self.passed = self.passed.saturating_add(time);
  }

  pub fn goes(&mut self, goal: f32) {
    if self.goal != goal {
      *self = Self {
        from: self.seen(),
        goal,
        passed: Duration::ZERO,
      };
    }
  }

  fn lasts(&self) -> Duration {
    if self.goal > 0.0 { LINE_GROWS } else { GOES }
  }

  pub fn seen(&self) -> f32 {
    self.from + (self.goal - self.from) * faded(self.passed, self.lasts())
  }

  pub fn is_over(&self) -> bool {
    self.passed >= self.lasts()
  }
}

#[derive(Default)]
struct Veiled {
  open: Vec<(u64, Fade)>,
  leaving: Vec<Fade>,
}

impl Veiled {
  /// One that opens in the place of another goes on from its dark, or the window would get brighter for a moment.
  fn follow(&mut self, open: &[u64]) {
    if self.open.iter().map(|(number, _)| number).eq(open) {
      return;
    }
    let before = mem::take(&mut self.open);
    let (mut stay, gone): (Vec<_>, Vec<_>) = before.into_iter().partition(|(number, _)| open.contains(number));
    self.leaving.extend(gone.into_iter().map(|(_, fade)| fade));
    self.leaving.sort_by(|one, other| one.seen().total_cmp(&other.seen()));
    for number in open {
      let known = stay.iter().position(|(own, _)| own == number);
      let fade = match known {
        Some(at) => stay.swap_remove(at).1,
        None => self.leaving.pop().unwrap_or(Fade::at(0.0)),
      };
      self.open.push((*number, fade));
    }
    self.open.iter_mut().for_each(|(_, fade)| fade.goes(1.0));
    self.leaving.iter_mut().for_each(|fade| fade.goes(0.0));
  }

  fn passes(&mut self, time: Duration) -> bool {
    let open = self.open.iter_mut().map(|(_, fade)| fade);
    for fade in open.chain(&mut self.leaving) {
      fade.passes(time);
    }
    self.leaving.retain(|fade| !fade.is_over());
    self.moves()
  }

  fn moves(&self) -> bool {
    !self.leaving.is_empty() || self.open.iter().any(|(_, fade)| !fade.is_over())
  }
}

/// The dark stays longer than its dialog, and lies over the title bar as well, which lurq's dialogs leave alone.
#[derive(Clone)]
pub(crate) struct Veils {
  veiled: Arc<Mutex<Veiled>>,
  moved: Signal<u32>,
}

impl Default for Veils {
  fn default() -> Self {
    Self {
      veiled: Arc::default(),
      moved: Signal::new(0),
    }
  }
}

impl Veils {
  pub fn frames(&self, ctx: &mut Ctx) -> FrameCallback {
    let veils = self.clone();
    let theme = ctx.app_ref().theme().clone();
    let frames = ctx.on_frame(move |frame| {
      let passed = if theme.reduced_motion() {
        GOES + LINE_GROWS
      } else {
        frame.delta
      };
      let goes_on = veils.with(|veiled| veiled.passes(passed));
      veils.moved.update(|times| *times = times.wrapping_add(1));
      goes_on
    });
    frames.cancel();
    frames
  }

  pub fn follow_and_move(&self, ctx: &Ctx, open: &[u64]) -> bool {
    self.with(|veiled| {
      veiled.follow(open);
      if ctx.reduced_motion() {
        veiled.passes(GOES + LINE_GROWS);
      }
      veiled.moves()
    })
  }

  pub fn seen(&self, number: u64) -> f32 {
    self.moved.get();
    self.with(|veiled| {
      let mut open = veiled.open.iter();
      open
        .find_map(|(own, fade)| (*own == number).then(|| fade.seen()))
        .unwrap_or(1.0)
    })
  }

  pub fn leaving(&self) -> Vec<f32> {
    self.moved.get();
    self.with(|veiled| veiled.leaving.iter().map(Fade::seen).collect())
  }

  fn with<T>(&self, does: impl FnOnce(&mut Veiled) -> T) -> T {
    does(&mut self.veiled.lock().unwrap_or_else(PoisonError::into_inner))
  }
}

pub(crate) fn dark(seen: f32) -> Column {
  let dark = Column::new().size(ALL, ALL).background(Shade::Scrim);
  if seen < 1.0 { dark.opacity(seen) } else { dark }
}

#[derive(Clone)]
pub(crate) struct Behind {
  pub number: u64,
  pub veils: Veils,
}

struct Veil(Option<Behind>);

impl Component for Veil {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self(ctx.use_context::<Behind>())
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    match &self.0 {
      Some(Behind { number, veils }) => dark(veils.seen(*number)).hit_test(HitTestBehavior::None),
      None => Column::new(),
    }
  }
}

pub(crate) fn before_the_dark(content: impl Into<Element>) -> Stack {
  // lurq keeps what closes for as long as anything in it folds, and would show all of it until then.
  let gone = Animation::new(from_seen(GOES_FROM, 0.0))
    .duration(Duration::ZERO)
    .fill_mode(AnimationFillMode::Forwards);
  Stack::new()
    .size(ALL, ALL)
    .exit_animation(gone)
    .child(Element::component_keyed::<Veil>("veil", ()))
    .child(content)
}
