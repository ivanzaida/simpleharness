use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use simpleharness_link::on_screen::{Point, Who};
use simpleharness_ui::marks::{ChatName, Corners, Cursor, Does, Frame, Line, Reach, Says, Sign};
use simpleharness_ui::theme::Space;

use super::crew::{Crew, Worker};
use super::place::{Area, Monitor, Seen, View};

const MARGIN: f32 = Space::Md.px();
const BETWEEN_SIGNS: f32 = Space::Sm.px();
const AROUND_A_PRESS: f32 = Space::Sm.px();
/// Each takes pictures as large as its window from the memory of the graphics card.
const MOST_FRAMES: usize = 8;
const WHOLE_FOR_WHO_COMES_BACK: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
  Frame { who: Who, window: i64 },
  FrameOfMonitor { who: Who, monitor: isize },
  Cursor { who: Who },
  Shadow { who: Who, monitor: isize },
  Sign { who: Who, monitor: isize },
  ChatName,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
  /// Below all that belongs to it, such as its menus.
  RightAbove(i64),
  AboveWhatBelongsTo(i64),
  BeforeAll,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Draws {
  Frame(Frame),
  Cursor { agent: Arc<str>, does: Does },
  Shadow(SignOf),
  Sign(SignOf),
  ChatName(ChatName),
}

#[derive(Clone, Debug, PartialEq)]
pub struct SignOf {
  pub agent: Arc<str>,
  pub says: Says,
  pub is_small: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
  pub key: Key,
  pub place: Area,
  pub stands: Stands,
  pub draws: Draws,
}

#[derive(Clone, Debug, Default)]
pub struct Touched {
  pub pointed: Option<(Who, isize)>,
  pub corners_dragged_to: HashMap<(Who, isize), Point>,
  /// While it is dragged it is where the pointer is, whatever lies there.
  pub held: Option<(Who, isize)>,
  pub came_back: Option<Instant>,
}

pub trait SizesWithoutScale {
  fn sign(&self, sign: &SignOf) -> (f32, f32);
  fn width_from_stop(&self, sign: &SignOf) -> Option<f32>;
  fn chat_name(&self, name: &ChatName) -> (f32, f32);
}

/// Of two at the same place the later one lies above.
pub fn scene(crew: &Crew, view: &View, touched: &Touched, now: Instant, sizes: &dyn SizesWithoutScale) -> Vec<Mark> {
  let mut marks = frames(crew, view);
  marks.extend(crew.all.iter().filter_map(|worker| cursor(worker, view, now)));
  marks.extend(signs(crew, view, touched, now, sizes));
  marks
}

fn frames(crew: &Crew, view: &View) -> Vec<Mark> {
  let mut marks = Vec::new();
  let mut around_window: HashMap<i64, i32> = HashMap::new();
  let mut around_monitor: HashMap<isize, i32> = HashMap::new();
  for worker in &crew.all {
    let frame = |corners, line| {
      Draws::Frame(Frame {
        agent: worker.agent.clone(),
        corners,
        line,
        is_faint: worker.is_waiting(),
      })
    };
    if let [_, _, ..] = worker.monitors() {
      let monitors = worker.monitors().iter().filter_map(|monitor| view.monitor(*monitor));
      for monitor in monitors.filter(|monitor| !view.filled_by_others.contains(&monitor.id)) {
        let others = around_monitor.entry(monitor.id).or_default();
        marks.push(Mark {
          key: Key::FrameOfMonitor {
            who: worker.who,
            monitor: monitor.id,
          },
          place: monitor
            .whole
            .grown(-*others * monitor.px(Line::Thick.width_with_contrast())),
          stands: Stands::BeforeAll,
          draws: frame(Corners::Square, Line::Thick),
        });
        *others += 1;
      }
      continue;
    }
    let in_sight = worker
      .used()
      .rev()
      .filter_map(|window| Some((window, view.in_sight(window)?)));
    for (window, seen) in in_sight.take(MOST_FRAMES) {
      let Some(monitor) = view.monitor_with_most_of(seen.place) else {
        continue;
      };
      let others = around_window.entry(window).or_default();
      marks.push(Mark {
        key: Key::Frame {
          who: worker.who,
          window,
        },
        place: around(seen, monitor, *others),
        stands: Stands::RightAbove(window),
        draws: frame(corners(seen, monitor), Line::Thin),
      });
      *others += 1;
    }
  }
  marks
}

fn corners(seen: &Seen, monitor: &Monitor) -> Corners {
  match seen.is_rounded && !fills(seen, monitor) {
    true => Corners::Window,
    false => Corners::Square,
  }
}

fn fills(seen: &Seen, monitor: &Monitor) -> bool {
  seen.is_maximized || seen.place.holds(monitor.work)
}

/// Inside the window where that ends with its monitor, for what is beyond lies on another one or under the taskbar.
fn around(seen: &Seen, monitor: &Monitor, others: i32) -> Area {
  let line = monitor.px(Line::Thin.width_with_contrast());
  let room = match monitor.work.holds(seen.place) || seen.is_maximized {
    true => monitor.work,
    false => monitor.whole,
  };
  if fills(seen, monitor) {
    let inside = seen.place.common(room).unwrap_or(seen.place);
    return inside.grown(-others * line);
  }
  let (place, outside) = (seen.place, seen.place.grown((others + 1) * line));
  // A window that sticks out of its monitor is framed where it is.
  let least = |own: i32, outside: i32, room: i32| if own >= room { outside.max(room) } else { outside };
  let most = |own: i32, outside: i32, room: i32| if own <= room { outside.min(room) } else { outside };
  Area {
    left: least(place.left, outside.left, room.left),
    top: least(place.top, outside.top, room.top),
    right: most(place.right, outside.right, room.right),
    bottom: most(place.bottom, outside.bottom, room.bottom),
  }
}

fn cursor(worker: &Worker, view: &View, now: Instant) -> Option<Mark> {
  let (hand, does) = (worker.hand()?, worker.hand_does(now)?);
  view.in_sight(hand.window())?;
  let (x, y) = hand.at(view, now);
  Some(Mark {
    key: Key::Cursor { who: worker.who },
    place: around_tip(view, x.round() as i32, y.round() as i32)?,
    stands: Stands::AboveWhatBelongsTo(hand.window()),
    draws: Draws::Cursor {
      agent: worker.agent.clone(),
      does,
    },
  })
}

/// Windows and lurq draw with the scale of the monitor that has most of the window, and that need not be the one with the tip.
fn around_tip(view: &View, x: i32, y: i32) -> Option<Area> {
  let with_scale_of = |monitor: &Monitor| {
    let Reach { left, top, .. } = Cursor::REACH_AROUND_TIP;
    let size = (Cursor::REACH_AROUND_TIP.width(), Cursor::REACH_AROUND_TIP.height());
    Area::at(x - monitor.px(left), y - monitor.px(top), monitor.size(size))
  };
  let own = view.monitor_with_most_of(Area::at(x, y, (1, 1)))?;
  let monitors = || [own].into_iter().chain(&view.monitors);
  let farthest_right = monitors().map(|monitor| with_scale_of(monitor).right).max()?;
  let farthest_down = monitors().map(|monitor| with_scale_of(monitor).bottom).max()?;
  // More room at the right or below changes nothing that is drawn, and a monitor there gets more of the window.
  for monitor in monitors() {
    let place = with_scale_of(monitor);
    for right in [place.right, farthest_right] {
      for bottom in [place.bottom, farthest_down] {
        let place = Area { right, bottom, ..place };
        if view.monitor_with_most_of(place)?.scale == monitor.scale {
          return Some(place);
        }
      }
    }
  }
  Some(with_scale_of(own))
}

fn signs(crew: &Crew, view: &View, touched: &Touched, now: Instant, sizes: &dyn SizesWithoutScale) -> Vec<Mark> {
  let is_back = |since: Instant| now.saturating_duration_since(since) < WHOLE_FOR_WHO_COMES_BACK;
  let is_back = touched.came_back.is_some_and(is_back);
  let needed: Vec<Point> = crew
    .all
    .iter()
    .filter_map(|worker| worker.hand())
    .filter(|hand| view.in_sight(hand.window()).is_some())
    .flat_map(|hand| hand.must_stay_free(view))
    .collect();
  let mut taken: Vec<Area> = Vec::new();
  let (mut shadows, mut signs, mut name) = (Vec::new(), Vec::new(), None);
  for worker in &crew.all {
    let Some(says) = worker.says() else { continue };
    for id in worker.monitors() {
      let Some(monitor) = view.monitor(*id) else { continue };
      let key = (worker.who, *id);
      let is_pointed = [touched.pointed, touched.held].contains(&Some(key));
      let mut sign = SignOf {
        agent: worker.agent.clone(),
        says: says.clone(),
        is_small: false,
      };
      let size = sizes.sign(&sign);
      let room = Room {
        view,
        taken: &taken,
        needed: &needed,
      };
      let (whole, monitor) = match touched.corners_dragged_to.get(&key) {
        Some(corner) => room.near(*corner, size, monitor, touched.held == Some(key)),
        None => (room.at_the_bottom(monitor, monitor.size(size)), monitor),
      };
      taken.push(whole);
      sign.is_small = worker.is_said_long_enough(now) && !is_pointed && !is_back;
      let place = match sign.is_small {
        true => small_within(whole, monitor.size(sizes.sign(&sign)), monitor),
        false => whole,
      };
      let mark = |key, place, draws| Mark {
        key,
        place,
        stands: Stands::BeforeAll,
        draws,
      };
      let (who, on) = key;
      let around = Sign::SHADOW;
      let shadow = Area {
        left: place.left - monitor.px(around.left),
        top: place.top - monitor.px(around.top),
        right: place.right + monitor.px(around.right),
        bottom: place.bottom + monitor.px(around.bottom),
      };
      shadows.push(mark(
        Key::Shadow { who, monitor: on },
        shadow,
        Draws::Shadow(sign.clone()),
      ));
      signs.push(mark(Key::Sign { who, monitor: on }, place, Draws::Sign(sign)));
      if is_pointed && !worker.chat_name.is_empty() {
        let shown = ChatName(worker.chat_name.clone());
        let beside = beside(place, monitor, monitor.size(sizes.chat_name(&shown)));
        name = Some(mark(Key::ChatName, beside, Draws::ChatName(shown)));
      }
    }
  }
  shadows.into_iter().chain(signs).chain(name).collect()
}

/// It has the room of the whole one, or it would go away from the pointer that makes it whole.
fn small_within(whole: Area, size: (i32, i32), monitor: &Monitor) -> Area {
  let is_at_the_right = whole.left + whole.right > monitor.work.left + monitor.work.right;
  let left = if is_at_the_right {
    whole.right - size.0
  } else {
    whole.left
  };
  Area::at(left, whole.top, size)
}

fn beside(sign: Area, monitor: &Monitor, size: (i32, i32)) -> Area {
  let gap = monitor.px(ChatName::FROM_THE_SIGN);
  let above = sign.top - gap - size.1;
  let top = if above >= monitor.work.top {
    above
  } else {
    sign.bottom + gap
  };
  Area::at(sign.left, top, size).moved_into(monitor.work)
}

struct Room<'view, 'now> {
  view: &'view View,
  taken: &'now [Area],
  needed: &'now [Point],
}

impl<'view> Room<'view, '_> {
  fn is_free(&self, place: Area, monitor: &Monitor) -> bool {
    let is_in = |other: &Area| place.common(*other).is_some();
    let near = place.grown(monitor.px(AROUND_A_PRESS));
    !self.taken.iter().any(is_in)
      && !self.view.signs_give_way_to.iter().any(is_in)
      && !self.needed.iter().any(|at| near.has(*at))
      && monitor.work.holds(place)
  }

  /// One above the other, away from where Windows shows its notices. The Start menu covers all but that end.
  fn at_the_bottom(&self, monitor: &Monitor, size: (i32, i32)) -> Area {
    let margin = monitor.px(MARGIN);
    let room = monitor.work.grown(-margin);
    let at_the_right = room.right - size.0;
    let columns = if self.view.are_notices_at_the_left {
      [at_the_right, room.left]
    } else {
      [room.left, at_the_right]
    };
    let is_covered = self.view.start_menu_on == Some(monitor.id);
    let step = size.1 + monitor.px(BETWEEN_SIGNS);
    let most = room.height() / step.max(1);
    let places = columns
      .into_iter()
      .skip(usize::from(is_covered))
      .flat_map(|left| (0..=most).map(move |nth| Area::at(left, room.bottom - size.1 - nth * step, size)));
    let usual = Area::at(columns[0], room.bottom - size.1, size);
    let mut free = places.filter(|place| self.is_free(*place, monitor));
    free.next().unwrap_or_else(|| usual.moved_into(monitor.work))
  }

  /// The corner can be on another monitor, and on one that is gone.
  fn near(&self, corner: Point, size: (f32, f32), own: &'view Monitor, is_held: bool) -> (Area, &'view Monitor) {
    let there = Area::at(corner.x, corner.y, (1, 1));
    let monitor = self.view.monitor_with_most_of(there).unwrap_or(own);
    let size = monitor.size(size);
    let wanted = Area::at(corner.x, corner.y, size).moved_into(monitor.work);
    if is_held {
      return (wanted, monitor);
    }
    if self.view.start_menu_on == Some(monitor.id) {
      return (self.at_the_bottom(monitor, size), monitor);
    }
    let step = size.1 + monitor.px(BETWEEN_SIGNS);
    let most = monitor.work.height() / step.max(1);
    let up_and_down = (1..=most).flat_map(|nth| [-nth, nth]);
    let places = [0].into_iter().chain(up_and_down).map(|nth| Area {
      top: wanted.top + nth * step,
      bottom: wanted.bottom + nth * step,
      ..wanted
    });
    let mut free = places.filter(|place| self.is_free(*place, monitor));
    (free.next().unwrap_or(wanted), monitor)
  }
}
