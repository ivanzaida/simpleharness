use std::time::{Duration, Instant};

use simpleharness::on_screen::crew::Crew;
use simpleharness::on_screen::hand::Moment;
use simpleharness::on_screen::place::{Area, Monitor, Seen, View};
use simpleharness::on_screen::scene::{Draws, Key, Mark, SignOf, SizesWithoutScale, Stands, Touched, scene};
use simpleharness::on_screen::stop::StopsThatWere;
use simpleharness_link::on_screen::{Act, Asks, AtWork, Order, Point, glide};
use simpleharness_link::told;
use simpleharness_ui::marks::{ChatName, Corners, Does, Line, Says};

use crate::support::words;

const LIST: i64 = 11;
const NOTES: i64 = 12;
const MENU: i64 = 13;
const CLAUDE: u64 = 1;
const CODEX: u64 = 2;

const MAIN: Monitor = Monitor {
  id: 1,
  whole: Area {
    left: 0,
    top: 0,
    right: 1920,
    bottom: 1080,
  },
  work: Area {
    left: 0,
    top: 0,
    right: 1920,
    bottom: 1032,
  },
  scale: 1.0,
};
const AT_THE_LEFT: Monitor = Monitor {
  id: 2,
  whole: Area {
    left: -2880,
    top: -200,
    right: 0,
    bottom: 1720,
  },
  work: Area {
    left: -2790,
    top: -200,
    right: 0,
    bottom: 1720,
  },
  scale: 1.5,
};

struct AsDrawn;

impl SizesWithoutScale for AsDrawn {
  fn sign(&self, sign: &SignOf) -> (f32, f32) {
    (if sign.is_small { 87.0 } else { 292.0 }, 36.0)
  }

  fn width_from_stop(&self, sign: &SignOf) -> Option<f32> {
    (sign.says != Says::WasStopped).then_some(49.0)
  }

  fn chat_name(&self, _: &ChatName) -> (f32, f32) {
    (140.0, 23.0)
  }
}

struct Played {
  crew: Crew,
  view: View,
  touched: Touched,
  now: Instant,
  is_still: bool,
}

impl Played {
  fn on(monitors: &[Monitor]) -> Self {
    Self {
      crew: Crew::default(),
      view: View {
        monitors: monitors.to_vec(),
        ..View::default()
      },
      touched: Touched::default(),
      now: Instant::now(),
      is_still: false,
    }
  }

  fn puts(&mut self, window: i64, place: Area) {
    let seen = Seen {
      place,
      is_in_sight: true,
      is_maximized: false,
      is_rounded: true,
      process: 7,
    };
    self.view.windows.insert(window, seen);
  }

  fn seen(&mut self, window: i64) -> &mut Seen {
    self.view.windows.get_mut(&window).unwrap()
  }

  fn tell(&mut self, order: Order) {
    let moment = Moment {
      view: &self.view,
      now: self.now,
      is_still: self.is_still,
    };
    self.crew.hears(order, &moment);
  }

  fn begins(&mut self, who: u64, agent: &str) {
    self.tell(Order::Begins(AtWork {
      who,
      agent: agent.into(),
      chat: who,
      chat_name: "Last CSV row missing".into(),
    }));
  }

  fn does(&mut self, who: u64, act: Act) {
    self.tell(Order::Does { who, act });
  }

  fn uses(&mut self, who: u64, window: i64) {
    self.does(
      who,
      Act::Uses {
        window,
        app: "Parcel List".into(),
      },
    );
  }

  fn goes(&mut self, who: u64, window: i64, to: Point) {
    self.does(who, Act::Goes { window, to });
  }

  fn waits(&mut self, time: Duration) {
    self.now += time;
  }

  fn marks(&mut self) -> Vec<Mark> {
    let moment = Moment {
      view: &self.view,
      now: self.now,
      is_still: self.is_still,
    };
    self.crew.settle(&moment);
    scene(&self.crew, &self.view, &self.touched, self.now, &AsDrawn)
  }

  fn mark(&mut self, key: Key) -> Option<Mark> {
    self.marks().into_iter().find(|mark| mark.key == key)
  }

  #[track_caller]
  fn place(&mut self, key: Key) -> Area {
    match self.mark(key) {
      Some(mark) => mark.place,
      None => panic!("there is no {key:?}"),
    }
  }

  fn frame(&mut self, who: u64, window: i64) -> Option<Mark> {
    self.mark(Key::Frame { who, window })
  }

  #[track_caller]
  fn sign(&mut self, who: u64, monitor: isize) -> Area {
    self.place(Key::Sign { who, monitor })
  }

  fn says(&mut self, who: u64) -> Option<(Says, bool)> {
    self.marks().into_iter().find_map(|mark| match (mark.key, mark.draws) {
      (Key::Sign { who: of, .. }, Draws::Sign(sign)) if of == who => Some((sign.says, sign.is_small)),
      _ => None,
    })
  }

  fn tip(&mut self, who: u64) -> Option<Point> {
    let place = self.mark(Key::Cursor { who })?.place;
    let scale = place.height() as f32 / 64.0;
    Some(Point {
      x: place.left + (20.0 * scale) as i32,
      y: place.top + (20.0 * scale) as i32,
    })
  }

  fn hand(&mut self, who: u64) -> Option<Does> {
    match self.mark(Key::Cursor { who })?.draws {
      Draws::Cursor { does, .. } => Some(does),
      _ => None,
    }
  }
}

fn at(x: i32, y: i32) -> Point {
  Point { x, y }
}

fn list() -> Area {
  Area::at(400, 200, (900, 600))
}

fn at_work() -> Played {
  let mut played = Played::on(&[MAIN]);
  played.puts(LIST, list());
  played.begins(CLAUDE, "Claude Code");
  played.uses(CLAUDE, LIST);
  played
}

fn with_two_monitors() -> Played {
  let mut played = Played::on(&[MAIN, AT_THE_LEFT]);
  played.puts(LIST, list());
  played.puts(NOTES, Area::at(-2000, 100, (1200, 900)));
  played.begins(CLAUDE, "Claude Code");
  played.uses(CLAUDE, LIST);
  played
}

#[test]
fn on_screen_frame_lies_around_its_window() {
  let mut played = at_work();
  let frame = played.frame(CLAUDE, LIST).unwrap();
  assert_eq!((frame.place, frame.stands), (list().grown(4), Stands::RightAbove(LIST)));
  let Draws::Frame(drawn) = frame.draws else {
    panic!("a frame is drawn")
  };
  assert_eq!(
    (drawn.corners, drawn.line, drawn.is_faint),
    (Corners::Window, Line::Thin, false)
  );
  played.seen(LIST).place = Area::at(-20, 900, (900, 600));
  assert_eq!(
    played.frame(CLAUDE, LIST).unwrap().place,
    Area::at(-20, 900, (900, 600)).grown(4),
    "what sticks out of the monitor is framed where it is"
  );
  played.seen(LIST).is_rounded = false;
  let Draws::Frame(drawn) = played.frame(CLAUDE, LIST).unwrap().draws else {
    panic!("a frame is drawn")
  };
  assert_eq!(drawn.corners, Corners::Square);
}

#[test]
fn on_screen_frame_lies_inside_where_the_window_ends_with_the_monitor() {
  let mut played = at_work();
  let left_half = Area::at(0, 0, (960, 1032));
  played.seen(LIST).place = left_half;
  let expected = Area {
    right: 964,
    ..left_half
  };
  assert_eq!(played.frame(CLAUDE, LIST).unwrap().place, expected);

  // Windows lets a maximised one stand out on every side.
  played.seen(LIST).place = MAIN.work.grown(8);
  played.seen(LIST).is_maximized = true;
  let frame = played.frame(CLAUDE, LIST).unwrap();
  let Draws::Frame(drawn) = frame.draws else {
    panic!("a frame is drawn")
  };
  assert_eq!((frame.place, drawn.corners), (MAIN.work, Corners::Square));

  played.seen(LIST).place = MAIN.whole;
  played.seen(LIST).is_maximized = false;
  assert_eq!(played.frame(CLAUDE, LIST).unwrap().place, MAIN.whole, "in full screen");
}

#[test]
fn on_screen_goes_with_a_window_that_is_put_away_or_closed() {
  let mut played = at_work();
  played.goes(CLAUDE, LIST, at(500, 300));
  assert!(played.frame(CLAUDE, LIST).is_some() && played.tip(CLAUDE).is_some());
  played.seen(LIST).is_in_sight = false;
  assert!(played.frame(CLAUDE, LIST).is_none() && played.tip(CLAUDE).is_none());
  assert_eq!(
    played.says(CLAUDE),
    Some((Says::Uses("Parcel List".into()), false)),
    "it is at work all the same"
  );
  played.seen(LIST).is_in_sight = true;
  assert!(played.frame(CLAUDE, LIST).is_some() && played.tip(CLAUDE).is_some());

  played.goes(CLAUDE, LIST, at(1200, 700));
  played.waits(Duration::from_millis(50));
  played.view.windows.clear();
  let sign = [
    Key::Shadow {
      who: CLAUDE,
      monitor: 1,
    },
    Key::Sign {
      who: CLAUDE,
      monitor: 1,
    },
  ];
  let keys = |played: &mut Played| played.marks().into_iter().map(|mark| mark.key).collect::<Vec<_>>();
  assert_eq!(keys(&mut played), sign, "it is at work until it says that it ends");
  // Windows can give the same number to a window of somebody else.
  played.puts(LIST, list());
  assert_eq!(keys(&mut played), sign);
  played.tell(Order::Ends { who: CLAUDE });
  assert!(played.marks().is_empty());
}

#[test]
fn on_screen_does_not_frame_a_stranger_with_the_number_of_a_window_that_has_gone() {
  let mut played = at_work();
  assert!(played.frame(CLAUDE, LIST).is_some());
  played.seen(LIST).process = 8;
  assert!(played.frame(CLAUDE, LIST).is_none());
}

#[test]
fn on_screen_two_chats_in_one_window_have_a_frame_each() {
  let mut played = at_work();
  played.begins(CODEX, "Codex");
  played.uses(CODEX, LIST);
  let [inner, outer] = [CLAUDE, CODEX].map(|who| played.frame(who, LIST).unwrap());
  assert_eq!((inner.place, outer.place), (list().grown(4), list().grown(8)));
  assert_eq!(inner.stands, outer.stands);
  played.seen(LIST).place = MAIN.work;
  let [outer, inner] = [CLAUDE, CODEX].map(|who| played.frame(who, LIST).unwrap());
  assert_eq!((outer.place, inner.place), (MAIN.work, MAIN.work.grown(-4)));
}

#[test]
fn on_screen_frames_the_eight_windows_that_were_used_last() {
  let mut played = Played::on(&[MAIN]);
  played.begins(CLAUDE, "Claude Code");
  for window in 100..120 {
    played.puts(window, Area::at(10 * (window as i32 - 100), 50, (600, 400)));
    played.uses(CLAUDE, window);
  }
  played.uses(CLAUDE, 113);
  let marks = played.marks();
  let mut framed: Vec<i64> = marks
    .iter()
    .filter_map(|mark| match mark.key {
      Key::Frame { window, .. } => Some(window),
      _ => None,
    })
    .collect();
  framed.sort_unstable();
  assert_eq!(framed, (112..120).collect::<Vec<_>>());
}

#[test]
fn on_screen_cursor_takes_as_long_as_the_hands_wait_for_it() {
  let mut played = at_work();
  let (here, there) = (at(500, 300), at(1100, 700));
  played.goes(CLAUDE, LIST, here);
  assert_eq!(played.tip(CLAUDE), Some(here), "the first time it is there at once");
  played.waits(Duration::from_secs(1));
  played.goes(CLAUDE, LIST, there);
  let whole = glide(here.exact(), there.exact());
  assert_eq!(played.tip(CLAUDE), Some(here));
  let mut before = here;
  for _ in 0..4 {
    played.waits(whole / 5);
    let now = played.tip(CLAUDE).unwrap();
    assert!((before.x + 1..there.x).contains(&now.x) && (before.y + 1..there.y).contains(&now.y));
    before = now;
  }
  played.waits(whole / 5 + Duration::from_millis(1));
  assert_eq!(played.tip(CLAUDE), Some(there));

  // The aim has found the same place, and then another one.
  played.goes(CLAUDE, LIST, here);
  played.waits(whole / 2);
  let half_way = played.tip(CLAUDE);
  played.goes(CLAUDE, LIST, here);
  assert_eq!(played.tip(CLAUDE), half_way);
  played.goes(CLAUDE, LIST, at(600, 300));
  assert_eq!(played.tip(CLAUDE), half_way, "it goes on from where it is");
  played.waits(whole);
  assert_eq!(played.tip(CLAUDE), Some(at(600, 300)));
}

#[test]
fn on_screen_cursor_is_there_at_once_without_the_animations_of_windows() {
  let mut played = at_work();
  played.goes(CLAUDE, LIST, at(500, 300));
  played.is_still = true;
  played.goes(CLAUDE, LIST, at(1100, 700));
  assert_eq!(played.tip(CLAUDE), Some(at(1100, 700)));
  let way = vec![at(500, 300), at(600, 400)];
  played.does(
    CLAUDE,
    Act::Drags {
      window: LIST,
      way,
      lasts: Duration::from_secs(1),
    },
  );
  assert_eq!(played.tip(CLAUDE), Some(at(600, 400)));
}

#[test]
fn on_screen_cursor_is_where_the_press_is_while_it_happens() {
  let mut played = at_work();
  let press = |at, number| Act::Presses {
    window: LIST,
    at,
    number,
  };
  played.does(CLAUDE, press(at(500, 300), 1));
  assert_eq!(
    played.hand(CLAUDE),
    Some(Does::Moves),
    "it is first shown with something else"
  );
  played.waits(Duration::from_millis(60));
  assert_eq!(played.hand(CLAUDE), Some(Does::Presses(1)));
  played.goes(CLAUDE, LIST, at(1100, 700));
  assert_eq!(played.hand(CLAUDE), Some(Does::Moves));
  played.waits(Duration::from_millis(20));
  played.does(CLAUDE, press(at(1100, 700), 2));
  assert_eq!(
    (played.tip(CLAUDE), played.hand(CLAUDE)),
    (Some(at(1100, 700)), Some(Does::Presses(2)))
  );
}

#[test]
fn on_screen_cursor_says_what_is_done() {
  let mut played = at_work();
  let types = |at| Act::Types { window: LIST, at };
  played.does(CLAUDE, types(None));
  assert_eq!(
    (played.tip(CLAUDE), played.hand(CLAUDE)),
    (Some(at(850, 500)), Some(Does::Types)),
    "the middle"
  );
  played.does(CLAUDE, types(Some(at(500, 300))));
  played.waits(Duration::from_secs(1));
  assert_eq!(
    (played.tip(CLAUDE), played.hand(CLAUDE)),
    (Some(at(500, 300)), Some(Does::Types))
  );
  played.does(CLAUDE, Act::Scrolls { window: LIST, at: None });
  assert_eq!(
    (played.tip(CLAUDE), played.hand(CLAUDE)),
    (Some(at(500, 300)), Some(Does::Scrolls))
  );
  played.does(CLAUDE, Act::Rests);
  assert_eq!(played.hand(CLAUDE), Some(Does::Moves));
}

#[test]
fn on_screen_cursor_follows_a_drag_the_whole_way() {
  let mut played = at_work();
  let way = vec![at(500, 300), at(700, 300), at(700, 500)];
  played.goes(CLAUDE, LIST, way[0]);
  let drags = |way: &[Point], lasts| Act::Drags {
    window: LIST,
    way: way.to_vec(),
    lasts,
  };
  played.does(CLAUDE, drags(&way, Duration::from_millis(800)));
  for (after, there) in [
    (0, way[0]),
    (200, at(600, 300)),
    (200, way[1]),
    (200, at(700, 400)),
    (200, way[2]),
    (900, way[2]),
  ] {
    played.waits(Duration::from_millis(after));
    assert_eq!(
      (played.tip(CLAUDE), played.hand(CLAUDE)),
      (Some(there), Some(Does::Holds))
    );
  }
  for step in [at(701, 501), at(900, 640)] {
    played.does(CLAUDE, drags(&[step], Duration::ZERO));
    assert_eq!(played.tip(CLAUDE), Some(step));
  }
  played.does(CLAUDE, drags(&[], Duration::ZERO));
  assert_eq!(played.tip(CLAUDE), Some(at(900, 640)));
}

#[test]
fn on_screen_cursor_has_the_scale_of_the_monitor_that_has_most_of_it() {
  let half_as_large_again = |id, left, top| {
    let whole = Area::at(left, top, (1920, 1080));
    let (work, scale) = (whole, 1.5);
    Monitor { id, whole, work, scale }
  };
  let (at_the_right, below) = (half_as_large_again(3, 1920, 0), half_as_large_again(4, 0, 1080));
  let mut played = Played::on(&[MAIN, AT_THE_LEFT, at_the_right, below]);
  played.puts(LIST, list());
  played.begins(CLAUDE, "Claude Code");
  played.uses(CLAUDE, LIST);
  let monitors = played.view.monitors.clone();
  let near_an_edge = (-80..40)
    .chain(1880..1940)
    .flat_map(|x| [500, 1040, 1060, 1075, 1085].map(|y| at(x, y)));
  for tip in near_an_edge.filter(|tip| monitors.iter().any(|monitor| monitor.whole.has(*tip))) {
    played.goes(CLAUDE, LIST, tip);
    played.waits(Duration::from_secs(1));
    let place = played.place(Key::Cursor { who: CLAUDE });
    let drawn_by = played.view.monitor_with_most_of(place).unwrap();
    let reach = Area {
      left: tip.x - drawn_by.px(20.0),
      top: tip.y - drawn_by.px(20.0),
      right: tip.x + drawn_by.px(60.0),
      bottom: tip.y + drawn_by.px(44.0),
    };
    assert_eq!((place.left, place.top), (reach.left, reach.top), "{tip:?}");
    assert!(place.holds(reach), "{tip:?}");
  }
  played.goes(CLAUDE, LIST, at(1910, 500));
  played.waits(Duration::from_secs(1));
  let cursor = played.place(Key::Cursor { who: CLAUDE });
  assert_eq!(cursor, Area::at(1880, 470, (120, 96)));
}

#[test]
fn on_screen_cursor_goes_along_with_its_window() {
  let mut played = with_two_monitors();
  played.goes(CLAUDE, LIST, at(500, 300));
  played.waits(Duration::from_secs(1));
  played.seen(LIST).place = Area::at(420, 180, (900, 600));
  assert_eq!(played.tip(CLAUDE), Some(at(520, 280)));
  // Onto the other monitor, where all of it is half as large again.
  played.seen(LIST).place = Area::at(-1800, 0, (1350, 900));
  assert_eq!(played.tip(CLAUDE), Some(at(-1650, 150)));
  played.seen(LIST).place = Area::at(400, 200, (80, 60));
  assert_eq!(played.tip(CLAUDE), Some(at(479, 259)));
}

#[test]
fn on_screen_cursor_outlives_the_menu_that_it_has_pressed() {
  let mut played = at_work();
  played.puts(MENU, Area::at(450, 250, (200, 300)));
  played.does(
    CLAUDE,
    Act::Presses {
      window: MENU,
      at: at(500, 300),
      number: 4,
    },
  );
  played.waits(Duration::from_millis(60));
  assert_eq!(
    played.mark(Key::Cursor { who: CLAUDE }).unwrap().stands,
    Stands::AboveWhatBelongsTo(MENU)
  );
  played.view.windows.remove(&MENU);
  let cursor = played.mark(Key::Cursor { who: CLAUDE }).unwrap();
  assert_eq!(cursor.stands, Stands::AboveWhatBelongsTo(LIST));
  assert_eq!(
    (played.tip(CLAUDE), played.hand(CLAUDE)),
    (Some(at(500, 300)), Some(Does::Presses(4)))
  );
}

#[test]
fn on_screen_sign_stands_at_the_bottom_left_and_gets_small() {
  let mut played = at_work();
  let whole = Area::at(12, 1032 - 12 - 36, (292, 36));
  let small = Area {
    right: 12 + 87,
    ..whole
  };
  assert_eq!(played.sign(CLAUDE, 1), whole);
  let shadow = played.place(Key::Shadow {
    who: CLAUDE,
    monitor: 1,
  });
  assert_eq!((shadow.left, shadow.bottom), (whole.left - 24, whole.bottom + 32));
  played.waits(Duration::from_millis(4900));
  assert_eq!(played.sign(CLAUDE, 1), whole);
  played.waits(Duration::from_millis(100));
  assert_eq!(played.sign(CLAUDE, 1), small);

  assert!(played.mark(Key::ChatName).is_none());
  played.touched.pointed = Some((CLAUDE, 1));
  assert_eq!(played.sign(CLAUDE, 1), whole, "under the pointer");
  assert_eq!(played.place(Key::ChatName), Area::at(12, whole.top - 4 - 23, (140, 23)));
  played.touched.pointed = None;
  assert_eq!(played.sign(CLAUDE, 1), small);

  played.touched.came_back = Some(played.now);
  assert_eq!(played.sign(CLAUDE, 1), whole);
  played.waits(Duration::from_secs(5));
  assert_eq!(played.sign(CLAUDE, 1), small);
  played.does(CLAUDE, Act::Starts { app: "Paint".into() });
  assert_eq!(played.sign(CLAUDE, 1), whole);
}

#[test]
fn on_screen_sign_does_not_go_away_from_the_pointer_that_makes_it_whole() {
  #[track_caller]
  fn stays(played: &mut Played, who: u64) -> Area {
    played.touched.pointed = None;
    let small = played.sign(who, 1);
    played.touched.pointed = Some((who, 1));
    let whole = played.sign(who, 1);
    assert_eq!((small.size(), whole.size()), ((87, 36), (292, 36)));
    assert!(whole.holds(small), "{small:?} is not in {whole:?}");
    whole
  }

  let mut played = at_work();
  played.seen(LIST).place = MAIN.work;
  let usual = played.sign(CLAUDE, 1);
  let only_under_the_whole_one = at(200, 1010);
  played.goes(CLAUDE, LIST, only_under_the_whole_one);
  played.waits(Duration::from_secs(5));
  assert_eq!(stays(&mut played, CLAUDE).bottom, usual.top - 8);

  played.view.start_menu_on = Some(1);
  played.goes(CLAUDE, LIST, at(1700, 1010));
  let whole = stays(&mut played, CLAUDE);
  assert_eq!((whole.right, whole.bottom), (1920 - 12, usual.top - 8));
  played.view.start_menu_on = None;

  played.goes(CLAUDE, LIST, at(1000, 500));
  played.begins(CODEX, "Codex");
  played.uses(CODEX, LIST);
  played.says(CODEX);
  played.waits(Duration::from_secs(5));
  // Small they have room beside each other.
  played.touched.corners_dragged_to = [((CLAUDE, 1), at(700, 90)), ((CODEX, 1), at(850, 90))].into();
  let [first, second] = [CLAUDE, CODEX].map(|who| stays(&mut played, who));
  assert_eq!(first, Area::at(700, 90, (292, 36)));
  assert!(second.common(first).is_none());
}

#[test]
fn on_screen_press_where_stop_was_a_moment_ago_still_means_it() {
  let mut played = Played::on(&[MAIN, AT_THE_LEFT]);
  played.puts(NOTES, Area::at(-2000, 100, (1200, 900)));
  played.begins(CLAUDE, "Claude Code");
  played.uses(CLAUDE, NOTES);
  let sign = Key::Sign {
    who: CLAUDE,
    monitor: 2,
  };
  played.says(CLAUDE);
  played.waits(Duration::from_secs(5));
  let small = played.mark(sign).unwrap();
  played.touched.pointed = Some((CLAUDE, 2));
  let whole = played.mark(sign).unwrap();
  let on_stop = |mark: &Mark| at(mark.place.right - 73, mark.place.top + 27);
  let (first, second) = (on_stop(&small), on_stop(&whole));

  let mut stops = StopsThatWere::default();
  let mut dragged = small.clone();
  dragged.place.left += 60;
  dragged.place.right += 60;
  stops.sees_a_change(&small, &dragged, played.now, &AsDrawn);
  assert!(
    !stops.was_there(sign, first, played.now),
    "it goes along with the pointer"
  );

  stops.sees_a_change(&small, &whole, played.now, &AsDrawn);
  assert!(stops.was_there(sign, first, played.now));
  assert!(!stops.was_there(sign, at(first.x - 2, first.y), played.now));
  assert!(!stops.was_there(sign, second, played.now));
  let of_another = Key::Sign { who: CODEX, monitor: 2 };
  assert!(!stops.was_there(of_another, first, played.now));

  played.waits(Duration::from_millis(400));
  played.does(CLAUDE, Act::Starts { app: "Paint".into() });
  let of_paint = played.mark(sign).unwrap();
  stops.sees_a_change(&whole, &of_paint, played.now, &AsDrawn);
  played.waits(Duration::from_millis(599));
  assert!([first, second].iter().all(|at| stops.was_there(sign, *at, played.now)));
  played.waits(Duration::from_millis(1));
  assert!(!stops.was_there(sign, first, played.now) && stops.was_there(sign, second, played.now));
  played.waits(Duration::from_millis(400));
  assert!(!stops.was_there(sign, second, played.now));
}

#[test]
fn on_screen_sign_has_its_place_on_every_monitor() {
  let mut played = Played::on(&[MAIN, AT_THE_LEFT]);
  played.puts(NOTES, Area::at(-2000, 100, (1200, 900)));
  played.begins(CLAUDE, "Claude Code");
  played.uses(CLAUDE, NOTES);
  // Beside the taskbar at the left, and half as large again.
  assert_eq!(played.sign(CLAUDE, 2), Area::at(-2790 + 18, 1720 - 18 - 54, (438, 54)));
  assert!(
    played
      .mark(Key::Sign {
        who: CLAUDE,
        monitor: 1
      })
      .is_none()
  );
  assert_eq!(
    played.frame(CLAUDE, NOTES).unwrap().place,
    Area::at(-2000, 100, (1200, 900)).grown(6)
  );
  played.goes(CLAUDE, NOTES, at(-1500, 500));
  let cursor = played.place(Key::Cursor { who: CLAUDE });
  assert_eq!(cursor, Area::at(-1530, 470, (120, 96)));
  played.seen(NOTES).is_in_sight = false;
  played.sign(CLAUDE, 2);
}

#[test]
fn on_screen_two_monitors_have_a_frame_and_a_sign_each() {
  let mut played = with_two_monitors();
  assert!(played.frame(CLAUDE, LIST).is_some());
  played.uses(CLAUDE, NOTES);
  assert_eq!(played.says(CLAUDE), Some((Says::UsesMonitors(2), false)));
  played.sign(CLAUDE, 1);
  played.sign(CLAUDE, 2);
  assert!(played.frame(CLAUDE, LIST).is_none() && played.frame(CLAUDE, NOTES).is_none());
  for monitor in [MAIN, AT_THE_LEFT] {
    let key = Key::FrameOfMonitor {
      who: CLAUDE,
      monitor: monitor.id,
    };
    let frame = played.mark(key).unwrap();
    let Draws::Frame(drawn) = frame.draws else {
      panic!("a frame is drawn")
    };
    assert_eq!((frame.place, frame.stands), (monitor.whole, Stands::BeforeAll));
    assert_eq!((drawn.corners, drawn.line), (Corners::Square, Line::Thick));
  }
  // A film on the main one.
  played.view.filled_by_others = vec![1];
  let key = |monitor| Key::FrameOfMonitor { who: CLAUDE, monitor };
  assert!(played.mark(key(1)).is_none() && played.mark(key(2)).is_some());
  played.sign(CLAUDE, 1);

  // It is unplugged, and Windows moves what was there.
  played.view.monitors = vec![MAIN];
  played.view.filled_by_others.clear();
  played.seen(NOTES).place = Area::at(300, 100, (1200, 900));
  assert_eq!(played.says(CLAUDE), Some((Says::Uses("Parcel List".into()), false)));
  assert!(played.mark(key(1)).is_none() && played.frame(CLAUDE, LIST).is_some());
  played.view.monitors.clear();
  assert!(played.marks().is_empty(), "there is none at all for a moment");
}

#[test]
fn on_screen_signs_of_two_agents_stand_above_each_other() {
  let mut played = at_work();
  played.begins(CODEX, "Codex");
  played.does(CODEX, Act::Starts { app: "Paint".into() });
  let [first, second] = [CLAUDE, CODEX].map(|who| played.sign(who, 1));
  assert_eq!(second.bottom, first.top - 8);
  assert_eq!(second.left, first.left);
  played.tell(Order::Ends { who: CLAUDE });
  assert_eq!(played.sign(CODEX, 1).bottom, first.bottom);
}

#[test]
fn on_screen_sign_moves_aside() {
  let mut played = at_work();
  played.seen(LIST).place = MAIN.work;
  let usual = played.sign(CLAUDE, 1);
  let under_it = at(usual.left + 40, usual.top + 10);
  played.goes(CLAUDE, LIST, under_it);
  let aside = played.sign(CLAUDE, 1);
  assert!(!aside.grown(8).has(under_it) && MAIN.work.holds(aside), "{aside:?}");
  played.begins(CODEX, "Codex");
  played.does(CODEX, Act::Starts { app: "Paint".into() });
  let other = played.sign(CODEX, 1);
  assert!(!other.has(under_it) && other.common(aside).is_none());
  played.tell(Order::Ends { who: CODEX });

  played.goes(CLAUDE, LIST, at(1000, 500));
  assert_eq!(played.sign(CLAUDE, 1), usual);
  let way = vec![at(1000, 500), under_it, at(1000, 600)];
  played.does(
    CLAUDE,
    Act::Drags {
      window: LIST,
      way,
      lasts: Duration::from_secs(1),
    },
  );
  assert_ne!(played.sign(CLAUDE, 1), usual);
  played.does(
    CLAUDE,
    Act::Goes {
      window: LIST,
      to: at(1000, 500),
    },
  );

  played.view.start_menu_on = Some(1);
  assert_eq!(played.sign(CLAUDE, 1).right, 1920 - 12);
  played.view.start_menu_on = Some(2);
  assert_eq!(played.sign(CLAUDE, 1), usual);
  // A taskbar that hides by itself has come out.
  played.view.signs_give_way_to = vec![Area::at(0, 1000, (1920, 80))];
  let above = played.sign(CLAUDE, 1);
  assert!(above.bottom <= 1000 && above.left == usual.left);
  played.view.signs_give_way_to.clear();
  played.view.are_notices_at_the_left = true;
  assert_eq!(played.sign(CLAUDE, 1).right, 1920 - 12);
}

#[test]
fn on_screen_sign_stays_where_it_was_dragged() {
  let mut played = with_two_monitors();
  let sign = (CLAUDE, 1);
  played.touched.corners_dragged_to.insert(sign, at(700, 90));
  assert_eq!(played.sign(CLAUDE, 1), Area::at(700, 90, (292, 36)));
  played.waits(Duration::from_secs(9));
  assert_eq!(played.sign(CLAUDE, 1), Area::at(700, 90, (87, 36)));
  played.touched.corners_dragged_to.insert(sign, at(1840, 90));
  let small = played.sign(CLAUDE, 1);
  assert_eq!(small, Area::at(1833, 90, (87, 36)));
  played.touched.pointed = Some(sign);
  assert!(played.sign(CLAUDE, 1).holds(small));

  // On the other monitor, half as large again.
  played.touched.corners_dragged_to.insert(sign, at(-1000, 90));
  assert_eq!(played.sign(CLAUDE, 1), Area::at(-1000, 90, (438, 54)));
  played.view.monitors = vec![MAIN];
  assert_eq!(played.sign(CLAUDE, 1), Area::at(0, 90, (292, 36)));

  played.touched.corners_dragged_to.insert(sign, at(700, 90));
  played.goes(CLAUDE, LIST, at(710, 100));
  let aside = played.sign(CLAUDE, 1);
  assert!(!aside.has(at(710, 100)) && aside.left == 700);
  played.touched.held = Some(sign);
  assert_eq!(
    played.sign(CLAUDE, 1),
    Area::at(700, 90, (292, 36)),
    "as long as it is in the hand of the person"
  );
  played.touched.held = None;
  played.view.start_menu_on = Some(1);
  assert_eq!(played.sign(CLAUDE, 1).right, 1920 - 12);
}

#[test]
fn on_screen_sign_says_what_matters_most() {
  let mut played = Played::on(&[MAIN]);
  played.puts(LIST, list());
  played.begins(CLAUDE, "Claude Code");
  assert_eq!(played.says(CLAUDE), None, "there is nothing to say yet");
  let says = |played: &mut Played| played.says(CLAUDE).unwrap();
  played.does(CLAUDE, Act::Starts { app: "Paint".into() });
  assert_eq!(says(&mut played).0, Says::Starts("Paint".into()));
  played.does(CLAUDE, Act::Rests);
  assert_eq!(played.says(CLAUDE), None, "it has not come");
  played.uses(CLAUDE, LIST);
  played.goes(CLAUDE, LIST, at(500, 300));
  assert_eq!(says(&mut played).0, Says::Uses("Parcel List".into()));
  played.tell(Order::WaitsForTheMouse {
    who: CLAUDE,
    has: "Codex".into(),
  });
  assert_eq!(says(&mut played).0, Says::WaitsForTheMouseOf("Codex".into()));
  assert_eq!(played.hand(CLAUDE), Some(Does::Waits));
  played.does(CLAUDE, Act::HasTheMouse(true));
  assert_eq!(
    (says(&mut played).0, played.hand(CLAUDE)),
    (Says::HasYourMouse, Some(Does::Moves))
  );
  played.does(CLAUDE, Act::WaitsForThePerson(true));
  assert_eq!(
    (says(&mut played).0, played.hand(CLAUDE)),
    (Says::WaitsForYou, Some(Does::Waits))
  );
  let Draws::Frame(frame) = played.frame(CLAUDE, LIST).unwrap().draws else {
    panic!("a frame is drawn")
  };
  assert!(frame.is_faint);
  for (what, expected) in [
    (Asks::Yes, Says::NeedsYourYes),
    (Asks::Question, Says::Asks),
    (Asks::Plan, Says::Plans),
  ] {
    played.tell(Order::Asks {
      who: CLAUDE,
      what: Some(what),
    });
    played.waits(Duration::from_secs(60));
    assert_eq!(says(&mut played), (expected, false), "it does not get small");
  }
  played.tell(Order::Asks {
    who: CLAUDE,
    what: None,
  });
  played.does(CLAUDE, Act::WaitsForThePerson(false));
  played.waits(Duration::from_secs(60));
  assert_eq!(says(&mut played), (Says::HasYourMouse, false));
  played.does(CLAUDE, Act::HasTheMouse(false));
  assert_eq!(says(&mut played), (Says::Uses("Parcel List".into()), false));
}

#[test]
fn on_screen_asks_in_the_words_of_the_notice_of_windows() {
  let agent = "Codex";
  for (sign, notice) in [
    ("marks.needs_your_yes", told!("notice.needs_yes", agent)),
    ("marks.asks", told!("notice.asks", agent)),
    ("marks.plans", told!("notice.plans", agent)),
  ] {
    assert_eq!(*words().t_args(sign, [("agent", agent)]), *notice.sentence);
  }
}

#[test]
fn on_screen_one_that_was_stopped_says_so_for_three_seconds() {
  let mut played = at_work();
  played.goes(CLAUDE, LIST, at(500, 300));
  played.tell(Order::Stopped { who: CLAUDE });
  // The hands have not heard of it yet.
  played.goes(CLAUDE, LIST, at(600, 300));
  let keys: Vec<Key> = played.marks().into_iter().map(|mark| mark.key).collect();
  assert_eq!(
    keys,
    [
      Key::Shadow {
        who: CLAUDE,
        monitor: 1
      },
      Key::Sign {
        who: CLAUDE,
        monitor: 1
      }
    ]
  );
  assert_eq!(played.says(CLAUDE), Some((Says::WasStopped, false)));
  played.waits(Duration::from_millis(2900));
  assert!(!played.marks().is_empty());
  played.waits(Duration::from_millis(100));
  assert!(played.marks().is_empty() && played.crew.all.is_empty());

  let mut played = at_work();
  played.tell(Order::Stopped { who: CLAUDE });
  played.begins(CLAUDE, "Claude Code");
  played.uses(CLAUDE, LIST);
  played.waits(Duration::from_secs(4));
  assert!(played.frame(CLAUDE, LIST).is_some());
}

#[test]
fn on_screen_is_told_nothing_of_one_that_never_began() {
  let mut played = Played::on(&[MAIN]);
  played.puts(LIST, list());
  played.uses(CLAUDE, LIST);
  played.goes(CLAUDE, LIST, at(500, 300));
  played.tell(Order::Stopped { who: CLAUDE });
  played.tell(Order::Ends { who: CLAUDE });
  assert!(played.marks().is_empty());
  // A new name of the chat leaves the rest as it is.
  played.begins(CLAUDE, "Claude Code");
  played.uses(CLAUDE, LIST);
  played.begins(CLAUDE, "Claude Code at work");
  assert_eq!(&*played.crew.all[0].agent, "Claude Code at work");
  assert!(played.frame(CLAUDE, LIST).is_some());
}
