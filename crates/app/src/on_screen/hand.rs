use std::time::{Duration, Instant};

use lurq::animation::Easing;
use simpleharness_link::on_screen::{Point, glide};
use simpleharness_ui::marks::Does;

use super::place::{Area, View};

/// It goes along with its window, which the person may move at any time.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
  window: i64,
  at: Point,
  stood: Option<(Area, f32)>,
}

impl Spot {
  fn on(view: &View, window: i64, at: Point) -> Self {
    let stood = view
      .in_sight(window)
      .map(|seen| (seen.place, scale_of(view, seen.place)));
    Self { window, at, stood }
  }

  fn now(&self, view: &View) -> (f32, f32) {
    let (Some((stood, scale)), Some(seen)) = (self.stood, view.in_sight(self.window)) else {
      return self.at.exact();
    };
    if seen.place == stood {
      return self.at.exact();
    }
    let larger = scale_of(view, seen.place) / scale;
    let from_corner = |at: i32, corner: i32| at.saturating_sub(corner) as f32 * larger;
    let (x, y) = (from_corner(self.at.x, stood.left), from_corner(self.at.y, stood.top));
    let (width, height) = (seen.place.width() as f32, seen.place.height() as f32);
    let was_inside = stood.has(self.at);
    let kept = |along: f32, side: f32| {
      if was_inside {
        along.min(side - 1.0).max(0.0)
      } else {
        along
      }
    };
    (
      seen.place.left as f32 + kept(x, width),
      seen.place.top as f32 + kept(y, height),
    )
  }
}

fn scale_of(view: &View, place: Area) -> f32 {
  view.monitor_of(place).map_or(1.0, |monitor| monitor.scale)
}

#[derive(Clone, Debug)]
pub struct Hand {
  pub does: Does,
  from: (f32, f32),
  /// Never empty.
  way: Vec<Spot>,
  began: Instant,
  lasts: Duration,
  appeared: Instant,
}

/// Rings are played for a press that comes after something else has been drawn.
const FIRST_DRAWN: Duration = Duration::from_millis(50);

pub struct Moment<'a> {
  pub view: &'a View,
  pub now: Instant,
  pub is_still: bool,
}

impl Hand {
  pub fn appears(moment: &Moment, window: i64, at: Point) -> Self {
    Self {
      does: Does::Moves,
      from: at.exact(),
      way: vec![Spot::on(moment.view, window, at)],
      began: moment.now,
      lasts: Duration::ZERO,
      appeared: moment.now,
    }
  }

  pub fn window(&self) -> i64 {
    self.way[0].window
  }

  pub fn goes(&mut self, moment: &Moment, window: i64, to: Point) {
    // The hands say it twice where the aim finds the same place.
    if self.way.len() == 1 && self.window() == window && self.way[0].now(moment.view) == to.exact() {
      return;
    }
    self.from = self.at(moment.view, moment.now);
    let lasts = glide(self.from, to.exact());
    self.follows(moment, window, &[to], lasts);
  }

  /// A press is told as it happens, so there is no time left to go there.
  pub fn is_at(&mut self, moment: &Moment, window: i64, at: Point) {
    self.from = at.exact();
    self.follows(moment, window, &[at], Duration::ZERO);
  }

  pub fn drags(&mut self, moment: &Moment, window: i64, way: &[Point], lasts: Duration) {
    self.does = Does::Holds;
    if way.is_empty() {
      return;
    }
    // From one point to the next, as the pointer of Windows goes under it.
    self.from = way[0].exact();
    self.follows(moment, window, way, lasts);
  }

  fn follows(&mut self, moment: &Moment, window: i64, way: &[Point], lasts: Duration) {
    self.way = way.iter().map(|at| Spot::on(moment.view, window, *at)).collect();
    self.began = moment.now;
    self.lasts = if moment.is_still { Duration::ZERO } else { lasts };
  }

  pub fn goes_over_to(&mut self, view: &View, window: i64) {
    for spot in &mut self.way {
      *spot = Spot::on(view, window, whole(spot.now(view)));
    }
  }

  pub fn is_on_its_way(&self, now: Instant) -> bool {
    now.saturating_duration_since(self.began) < self.lasts
  }

  /// Which it is drawn with, for one that has only just come has played no press yet.
  pub fn shown(&self, now: Instant) -> Does {
    match self.does {
      Does::Presses(_) if self.is_new(now) => Does::Moves,
      does => does,
    }
  }

  pub fn is_new(&self, now: Instant) -> bool {
    now.saturating_duration_since(self.appeared) < FIRST_DRAWN
  }

  pub fn at(&self, view: &View, now: Instant) -> (f32, f32) {
    let last = self.way.len() - 1;
    let gone = now.saturating_duration_since(self.began);
    if gone >= self.lasts {
      return self.way[last].now(view);
    }
    let part = gone.as_secs_f32() / self.lasts.as_secs_f32();
    if last == 0 {
      let part = Easing::EASE_IN_OUT.evaluate(part.into()) as f32;
      return between(self.from, self.way[0].now(view), part);
    }
    let along = part * last as f32;
    let step = (along as usize).min(last - 1);
    between(
      self.way[step].now(view),
      self.way[step + 1].now(view),
      along - step as f32,
    )
  }

  /// The places where something has to be free for it.
  pub fn needs(&self, view: &View) -> Vec<Point> {
    self.way.iter().map(|spot| whole(spot.now(view))).collect()
  }
}

fn whole((x, y): (f32, f32)) -> Point {
  Point {
    x: x.round() as i32,
    y: y.round() as i32,
  }
}

fn between(from: (f32, f32), to: (f32, f32), part: f32) -> (f32, f32) {
  (from.0 + (to.0 - from.0) * part, from.1 + (to.1 - from.1) * part)
}
