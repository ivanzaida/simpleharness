use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use simpleharness_link::on_screen::{self, Act, LONGEST_GLIDE, glide};

use crate::hands::{App, Area, Call, Handle, Point, Trouble, window};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
  pub window: Handle,
  pub at: Point,
}

pub struct Shown {
  call: Call,
  cursor: Option<Cursor>,
  doing: Option<Doing>,
  has_no_animations: bool,
  may_wait_in_this_action: Duration,
  has_the_mouse: bool,
  waits_for_the_person: bool,
}

struct Cursor {
  on: Spot,
  window_stood: Area,
  arrives: Instant,
}

#[derive(PartialEq)]
enum Doing {
  Starts,
  Types(Handle, Option<Point>),
  Scrolls(Spot),
  Drags,
}

impl Cursor {
  fn new(on: Spot, arrives: Instant) -> Self {
    Self {
      on,
      window_stood: window::place_in_sight(on.window),
      arrives,
    }
  }

  /// It goes along with its window. `None` where that has another size by now, for then it is somewhere else in it.
  fn aims_at(&self) -> Option<Point> {
    let (stood, stands) = (self.window_stood, window::place_in_sight(self.on.window));
    ((stood.width, stood.height) == (stands.width, stands.height)).then(|| Point {
      x: self.on.at.x + stands.x - stood.x,
      y: self.on.at.y + stands.y - stood.y,
    })
  }
}

impl Shown {
  pub fn new(call: Call) -> Self {
    Self {
      call,
      cursor: None,
      doing: None,
      has_no_animations: false,
      may_wait_in_this_action: Duration::ZERO,
      has_the_mouse: false,
      waits_for_the_person: false,
    }
  }

  pub fn begins_an_action(&mut self, has_no_animations: bool) {
    self.has_no_animations = has_no_animations;
    self.may_wait_in_this_action = LONGEST_GLIDE;
  }

  pub fn starts(&mut self, app: &App) {
    self.doing = Some(Doing::Starts);
    self.tells(&Act::Starts { app: app.name.clone() });
  }

  pub fn uses(&mut self, window: Handle, app: &App) {
    self.doing = None;
    self.tells(&Act::Uses {
      window: number_of(window),
      app: app.name.clone(),
    });
  }

  pub fn goes(&mut self, to: Spot) {
    if self.sets_out(to) {
      self.doing = None;
      self.tells(&Act::Goes {
        window: number_of(to.window),
        to: exact(to.at),
      });
    }
  }

  pub fn is_in(&self, window: Handle) -> bool {
    self.cursor.as_ref().is_some_and(|cursor| cursor.on.window == window)
  }

  /// `false` if it is there, or on its way there.
  fn sets_out(&mut self, to: Spot) -> bool {
    let now = Instant::now();
    let aims_at = self.cursor.as_ref().and_then(Cursor::aims_at);
    if self.is_in(to.window) && aims_at == Some(to.at) {
      return false;
    }
    let is_there = self.cursor.as_ref().is_some_and(|cursor| cursor.arrives <= now);
    let lasts = match aims_at.filter(|_| is_there) {
      _ if self.has_no_animations => Duration::ZERO,
      Some(from) => glide(exact(from).exact(), exact(to.at).exact()),
      // Nobody knows from where it goes, as at the beginning of a call.
      None => LONGEST_GLIDE,
    };
    self.cursor = Some(Cursor::new(to, now + lasts));
    true
  }

  pub fn is_on_its_way(&self) -> bool {
    !self.rest().is_zero()
  }

  /// `true` if it had to, and then all that was looked at before that is old.
  pub fn waits(&mut self) -> Result<bool, Trouble> {
    let rest = self.rest();
    if rest.is_zero() {
      return Ok(false);
    }
    let began = Instant::now();
    let waited = self.call.stop.wait(rest);
    self.may_wait_in_this_action = self.may_wait_in_this_action.saturating_sub(began.elapsed());
    waited.map(|()| true)
  }

  fn rest(&self) -> Duration {
    let Some(cursor) = &self.cursor else {
      return Duration::ZERO;
    };
    let left = cursor.arrives.saturating_duration_since(Instant::now());
    let rest = left.min(self.may_wait_in_this_action);
    match !rest.is_zero() && self.call.is_watched() {
      true => rest,
      false => Duration::ZERO,
    }
  }

  pub fn presses(&mut self, on: Spot, times: u32) {
    self.doing = None;
    for _ in 0..times {
      self.tells(&Act::Presses {
        window: number_of(on.window),
        at: exact(on.at),
        number: next_press(),
      });
    }
    self.cursor = Some(Cursor::new(on, Instant::now()));
  }

  pub fn types(&mut self, window: Handle, at: Option<Point>) {
    if !self.begins(Doing::Types(window, at)) {
      return;
    }
    match at {
      Some(at) => drop(self.sets_out(Spot { window, at })),
      None if self.is_in(window) => {}
      None => self.cursor = None,
    }
    self.tells(&Act::Types {
      window: number_of(window),
      at: at.map(exact),
    });
  }

  pub fn scrolls(&mut self, on: Spot) {
    if self.begins(Doing::Scrolls(on)) {
      self.sets_out(on);
      self.tells(&Act::Scrolls {
        window: number_of(on.window),
        at: Some(exact(on.at)),
      });
    }
  }

  /// One by messages is over at once, and is drawn for as long as a glide.
  pub fn drags_at_once(&mut self, window: Handle, way: &[Point]) {
    let [first, .., last] = way else { return };
    self.drags(window, way, glide(exact(*first).exact(), exact(*last).exact()));
  }

  pub fn drags_to(&mut self, on: Spot) {
    self.drags(on.window, &[on.at], Duration::ZERO);
  }

  fn drags(&mut self, window: Handle, way: &[Point], lasts: Duration) {
    let Some(at) = way.last().copied() else { return };
    self.doing = Some(Doing::Drags);
    self.tells(&Act::Drags {
      window: number_of(window),
      way: way.iter().copied().map(exact).collect(),
      lasts,
    });
    let lasts = if self.has_no_animations { Duration::ZERO } else { lasts };
    self.cursor = Some(Cursor::new(Spot { window, at }, Instant::now() + lasts));
  }

  fn begins(&mut self, doing: Doing) -> bool {
    let is_new = self.doing.as_ref() != Some(&doing);
    self.doing = Some(doing);
    is_new
  }

  /// Not while it is still drawn, or nobody would see that it was done.
  pub fn rests_once_there(&mut self) {
    if self
      .cursor
      .as_ref()
      .is_none_or(|cursor| cursor.arrives <= Instant::now())
    {
      self.rests();
    }
  }

  pub fn rests(&mut self) {
    if self.doing.take().is_some() {
      self.tells(&Act::Rests);
    }
  }

  pub fn has_the_mouse(&mut self, has: bool) {
    if self.has_the_mouse != has {
      self.has_the_mouse = has;
      self.tells(&Act::HasTheMouse(has));
    }
  }

  pub fn waits_for_the_person(&mut self, waits: bool) {
    if self.waits_for_the_person != waits {
      self.waits_for_the_person = waits;
      self.tells(&Act::WaitsForThePerson(waits));
    }
  }

  fn tells(&self, act: &Act) {
    self.call.does(act);
  }
}

fn number_of(window: Handle) -> i64 {
  window.0 as i64
}

fn exact(point: Point) -> on_screen::Point {
  on_screen::Point { x: point.x, y: point.y }
}

/// The cursor outlives this program, and the next one must not begin with a number that was there. Nobody presses a thousand
/// times a second for long.
fn next_press() -> u64 {
  static NEXT: LazyLock<AtomicU64> = LazyLock::new(|| {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    AtomicU64::new(since.as_millis() as u64)
  });
  NEXT.fetch_add(1, Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
  use std::cell::{Cell, RefCell};
  use std::rc::Rc;

  use super::*;
  use crate::hands::{Did, Runner, Stop, Why, Wish};

  #[derive(Default)]
  struct Watches {
    told: RefCell<Vec<Act>>,
    is_there: Cell<bool>,
  }

  impl Runner for Watches {
    fn may(&self, _: &Wish) -> Result<(), Trouble> {
      Ok(())
    }

    fn did(&self, _: &Did) {}

    fn does(&self, act: &Act) {
      self.told.borrow_mut().push(act.clone());
    }

    fn is_watched(&self) -> bool {
      self.is_there.get()
    }

    fn has_lost_sight(&self) -> bool {
      false
    }
  }

  const NO_WINDOW: Handle = Handle(0);

  fn at(x: i32) -> Spot {
    Spot {
      window: NO_WINDOW,
      at: Point { x, y: 0 },
    }
  }

  fn shown(is_there: bool) -> (Rc<Watches>, Stop, Shown) {
    let watches = Rc::new(Watches::default());
    watches.is_there.set(is_there);
    let stop = Stop::never();
    let mut shown = Shown::new(Call::new(stop.clone(), watches.clone()));
    shown.begins_an_action(false);
    (watches, stop, shown)
  }

  #[test]
  fn hands_wait_for_their_cursor_only_while_somebody_shows_it() {
    let (watches, _, mut shown) = shown(false);
    shown.goes(at(100));
    assert_eq!((shown.is_on_its_way(), shown.waits()), (false, Ok(false)));
    assert_eq!(watches.told.borrow().len(), 1);

    watches.is_there.set(true);
    shown.goes(at(5_000));
    let began = Instant::now();
    assert_eq!((shown.is_on_its_way(), shown.waits()), (true, Ok(true)));
    assert!(began.elapsed() >= LONGEST_GLIDE / 2);

    for _ in 0..20 {
      shown.begins_an_action(false);
      shown.presses(at(5_000), 1);
      shown.goes(at(5_000));
      assert_eq!((shown.is_on_its_way(), shown.waits()), (false, Ok(false)));
    }

    shown.begins_an_action(false);
    shown.goes(at(9_000));
    watches.is_there.set(false);
    assert_eq!((shown.is_on_its_way(), shown.waits()), (false, Ok(false)));

    watches.is_there.set(true);
    shown.begins_an_action(true);
    shown.goes(at(100));
    assert_eq!((shown.is_on_its_way(), shown.waits()), (false, Ok(false)));
  }

  #[test]
  fn hands_wait_no_longer_for_their_cursor_however_often_they_go_elsewhere() {
    let (_, _, mut shown) = shown(true);
    for x in 1..100 {
      shown.goes(at(x * 5_000));
      shown.waits().unwrap();
    }
    assert_eq!(
      (shown.may_wait_in_this_action, shown.is_on_its_way()),
      (Duration::ZERO, false)
    );
    shown.begins_an_action(false);
    shown.goes(at(0));
    assert!(shown.is_on_its_way());
  }

  #[test]
  fn hands_that_wait_for_their_cursor_hear_a_stop() {
    let (_, stop, mut shown) = shown(true);
    shown.goes(at(100));
    stop.now(Why::Esc);
    assert_eq!(shown.waits(), Err(Trouble::Stopped(Why::Esc)));
  }

  #[test]
  fn hands_tell_each_thing_once() {
    let (watches, _, mut shown) = shown(false);
    let told = |shown: &mut Shown, does: &dyn Fn(&mut Shown)| {
      does(shown);
      does(shown);
      watches.told.take()
    };
    let (on, to) = (at(7), exact(at(7).at));
    let (window, at) = (0, Some(to));
    assert_eq!(told(&mut shown, &|shown| shown.goes(on)), [Act::Goes { window, to }]);
    assert_eq!(
      told(&mut shown, &|shown| shown.types(NO_WINDOW, Some(on.at))),
      [Act::Types { window, at }]
    );
    assert_eq!(
      told(&mut shown, &|shown| shown.scrolls(on)),
      [Act::Scrolls { window, at }]
    );
    // It stands there already.
    assert_eq!(told(&mut shown, &|shown| shown.goes(on)), []);
    assert_eq!(told(&mut shown, &Shown::rests), [Act::Rests]);
    let has = |shown: &mut Shown| shown.has_the_mouse(true);
    assert_eq!(told(&mut shown, &has), [Act::HasTheMouse(true)]);
    let waits = |shown: &mut Shown| shown.waits_for_the_person(true);
    assert_eq!(told(&mut shown, &waits), [Act::WaitsForThePerson(true)]);

    shown.presses(on, 2);
    let numbers: Vec<u64> = watches
      .told
      .take()
      .into_iter()
      .map(|act| match act {
        Act::Presses { number, .. } => number,
        other => panic!("{other:?}"),
      })
      .collect();
    assert!(numbers[0] != numbers[1] && numbers.len() == 2, "{numbers:?}");
  }
}
