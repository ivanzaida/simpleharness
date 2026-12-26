use std::fs;
use std::thread::sleep;
use std::time::{Duration, Instant};

use simpleharness::on_screen::order::is_topmost;
use simpleharness::on_screen::place::Area;
use simpleharness_link::on_screen::{Act, Asks, Order, Point, Said, WINDOW_PROPERTY};
use windows_sys::Win32::UI::WindowsAndMessaging::{
  GW_OWNER, GWL_EXSTYLE, GetForegroundWindow, GetWindow, GetWindowDisplayAffinity, GetWindowLongPtrW, HWND_NOTOPMOST,
  HWND_TOPMOST, PostMessageW, SW_HIDE, SW_SHOWNOACTIVATE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WS_EX_APPWINDOW,
  WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_MAXIMIZE,
};

use super::camera::{Shot, keep, monitor};
use super::program::{Program, lets_through, turn, uses};
use super::windows::{
  Windows, beside_the_monitors, front_first_among, has_property, hwnd, lies_right_above, move_to, place, process, put,
  raise, set_style, show, until, window_at,
};

const CLAUDE: u64 = 1;
const CODEX: u64 = 2;
const SOON: Duration = Duration::from_millis(50);

/// All is told in the pixels of the design, for the real monitor beside the made-up ones has a scale.
struct Ground {
  scale: f32,
  whole: Area,
  work: Area,
}

impl Ground {
  fn new(nth: i32) -> Self {
    let (x, y) = beside_the_monitors();
    let scale = simpleharness::on_screen::desktop::scale_near(Area::at(x, y, (100, 100)));
    let px = |logical: f32| (logical * scale).round() as i32;
    let whole = Area::at(x, y - nth * (px(900.0) + 200), (px(1536.0), px(900.0)));
    let work = Area {
      bottom: whole.bottom - px(48.0),
      ..whole
    };
    Self { scale, whole, work }
  }

  fn px(&self, logical: f32) -> i32 {
    (logical * self.scale).round() as i32
  }

  fn at(&self, x: f32, y: f32) -> Point {
    Point {
      x: self.whole.left + self.px(x),
      y: self.whole.top + self.px(y),
    }
  }

  fn area(&self, x: f32, y: f32, width: f32, height: f32) -> Area {
    let corner = self.at(x, y);
    Area::at(corner.x, corner.y, (self.px(width), self.px(height)))
  }

  fn both(&self) -> (Area, Area) {
    (self.whole, self.work)
  }
}

#[track_caller]
fn takes_no_focus(program: &Program) {
  // SAFETY: it only asks.
  let front = unsafe { GetForegroundWindow() } as i64;
  assert_ne!(process(front), program.id());
}

#[test]
fn on_screen_program_ends_with_its_input_whatever_was_said() {
  let _turn = turn();
  let ground = Ground::new(0);
  let windows = Windows::new();
  let used = windows.open(ground.area(300.0, 100.0, 600.0, 400.0));
  let mut program = Program::ready(&[ground.both()]);
  let began = Instant::now();
  assert_eq!(
    [(); 2].map(|()| program.next(Duration::from_secs(20))),
    [Said::Alive; 2]
  );
  assert!(began.elapsed() > Duration::from_millis(1500));

  // Of a newer runner, of a program that has printed something there, and none at all.
  program.writes(b"{\"flies\": {\"who\": 1}}\n");
  program.writes(b"{\"does\": {\"who\": 1, \"act\": {\"flies\": {\"window\": 7}}}}\n");
  program.writes(b"Loading a printer driver\n\n\xFF\xFE\n");
  program.does(CLAUDE, uses(used));
  program.begins(CLAUDE, "Claude Code");
  program.does(CLAUDE, uses(i64::MIN));
  program.does(CLAUDE, uses(used));
  program.awaits(place(used).unwrap().grown(ground.px(4.0)));
  takes_no_focus(&program);

  let line = Order::Ends { who: CLAUDE }.line();
  program.writes(&line.as_bytes()[..12]);
  let marks = program.marks_front_first();
  program.close_input();
  let status = program.ends();
  assert!(status.success(), "{status}");
  assert!(
    marks.into_iter().all(|mark| place(mark).is_none()),
    "nothing is left on the screen"
  );
}

#[test]
fn on_screen_frame_is_right_above_its_window_and_goes_with_it() {
  let _turn = turn();
  let ground = Ground::new(0);
  let windows = Windows::new();
  let used = windows.open(ground.area(300.0, 100.0, 600.0, 400.0));
  let theirs = windows.open(ground.area(700.0, 300.0, 600.0, 400.0));
  let mut program = Program::ready(&[ground.both()]);
  program.begins(CLAUDE, "Claude Code");
  program.does(CLAUDE, uses(used));
  let line = ground.px(4.0);
  let frame = program.awaits(place(used).unwrap().grown(line));
  until("the frame has its place in the order", || {
    lies_right_above(frame, used).then_some(())
  });
  assert_eq!(
    front_first_among(&[used, theirs, frame]),
    [theirs, frame, used],
    "their window covers both"
  );
  assert!(!is_topmost(frame));
  // SAFETY: it only asks.
  let owner = unsafe { GetWindow(hwnd(frame), GW_OWNER) };
  assert!(owner.is_null(), "or it would be in the picture that the agent takes");

  let middle = place(used).unwrap();
  let (x, y) = (middle.left + 20, middle.top + 20);
  assert_eq!(window_at(x, y), used, "the pointer goes through the frame");
  assert_eq!(window_at(middle.left + 2, middle.top + 40), used);

  // Windows may be busy with something else for a moment, so it counts how fast it can be.
  let mut moved = Duration::MAX;
  for step in 1..=10 {
    let to = Area::at(middle.left + step * 9, middle.top - step * 5, middle.size());
    move_to(used, to);
    let began = Instant::now();
    until("the frame has followed", || {
      (place(frame) == Some(to.grown(line))).then_some(())
    });
    moved = moved.min(began.elapsed());
    sleep(Duration::from_millis(5));
  }
  assert!(moved <= SOON, "{moved:?}");
  let larger = ground.area(200.0, 80.0, 800.0, 500.0);
  move_to(used, larger);
  until("the frame has grown", || {
    (place(frame) == Some(larger.grown(line))).then_some(())
  });

  let mut raised = Duration::MAX;
  for front in [used, theirs].repeat(5) {
    raise(front);
    let began = Instant::now();
    until("the frame is right above it again", || {
      lies_right_above(frame, used).then_some(())
    });
    raised = raised.min(began.elapsed());
    assert_eq!(front_first_among(&[used, theirs])[0], front);
    sleep(Duration::from_millis(5));
  }
  assert!(raised <= SOON, "{raised:?}");

  put(used, HWND_TOPMOST);
  until("the frame is before all others too", || {
    (is_topmost(frame) && lies_right_above(frame, used)).then_some(())
  });
  put(used, HWND_NOTOPMOST);
  until("the frame is one of many again", || {
    (!is_topmost(frame) && lies_right_above(frame, used)).then_some(())
  });

  // As one that is maximised counts, wherever it stands.
  windows.does(move || set_style(used, WS_MAXIMIZE, true));
  move_to(used, ground.work.grown(line));
  until("the frame lies inside of it", || {
    (place(frame) == Some(ground.work)).then_some(())
  });
  windows.does(move || set_style(used, WS_MAXIMIZE, false));
  move_to(used, middle);
  until("it lies around it again", || {
    (place(frame) == Some(middle.grown(line))).then_some(())
  });

  windows.does(move || show(used, SW_HIDE));
  until("nothing is around a window that is put away", || {
    program.mark_at(middle.grown(line)).is_none().then_some(())
  });
  assert_eq!(program.signs().len(), 1);
  windows.does(move || show(used, SW_SHOWNOACTIVATE));
  program.awaits(middle.grown(line));
  windows.close(used);
  until("nothing is around one that is closed", || {
    (program.marks_front_first().len() == 2).then_some(())
  });
  takes_no_focus(&program);
}

#[test]
fn on_screen_cursor_lies_above_the_menus_of_its_window() {
  let _turn = turn();
  let ground = Ground::new(0);
  let windows = Windows::new();
  let used = windows.open(ground.area(300.0, 100.0, 600.0, 400.0));
  let menu = windows.open_with(ground.area(400.0, 200.0, 160.0, 200.0), 0, used);
  let theirs = windows.open(ground.area(700.0, 300.0, 600.0, 400.0));
  let mut program = Program::ready(&[ground.both()]);
  program.begins(CLAUDE, "Claude Code");
  program.does(CLAUDE, uses(used));
  let cursor_at = |to: Point| {
    let (left, top) = (to.x - ground.px(20.0), to.y - ground.px(20.0));
    Area::at(left, top, (ground.px(80.0), ground.px(64.0)))
  };
  let here = ground.at(450.0, 250.0);
  program.does(CLAUDE, Act::Goes { window: used, to: here });
  let frame = program.awaits(place(used).unwrap().grown(ground.px(4.0)));
  let cursor = program.awaits(cursor_at(here));
  let all = [used, menu, theirs, frame, cursor];
  until("all have their places in the order", || {
    (front_first_among(&all) == [theirs, cursor, menu, frame, used]).then_some(())
  });
  assert_eq!(window_at(here.x, here.y), menu, "a press goes through the cursor");

  let ring = ground.px(20.0) - ground.px(17.0) + 1;
  let covers = |shot: &Shot| shot.covers(ring, ground.px(20.0));
  until("the arrow is drawn", || {
    let shot = Shot::of(cursor);
    (shot.covers(ground.px(24.0), ground.px(24.0)) == 255 && covers(&shot) == 0).then_some(())
  });
  program.does(
    CLAUDE,
    Act::Presses {
      window: used,
      at: here,
      number: 1,
    },
  );
  until("the rings are drawn", || (covers(&Shot::of(cursor)) > 0).then_some(()));
  until("they have gone", || (covers(&Shot::of(cursor)) == 0).then_some(()));

  let there = ground.at(800.0, 420.0);
  program.does(
    CLAUDE,
    Act::Goes {
      window: used,
      to: there,
    },
  );
  let mut on_its_way = 0;
  until("it is there", || {
    let now = place(cursor)?;
    on_its_way += u32::from(now != cursor_at(here) && now != cursor_at(there));
    (now == cursor_at(there)).then_some(())
  });
  assert!(on_its_way > 0, "it glides");
  windows.close(menu);
  until("it is right above the frame", || {
    lies_right_above(cursor, frame).then_some(())
  });

  program.does(CLAUDE, Act::Goes { window: used, to: here });
  windows.close(used);
  until("only the sign and its shadow are left", || {
    (program.marks_front_first().len() == 2).then_some(())
  });
}

fn press(window: i64, message: u32, at: (i32, i32)) {
  let place = (at.1 << 16 | at.0 & 0xFFFF) as isize;
  // SAFETY: the window is one of the program that the test has started, and no pointer is handed over.
  unsafe {
    PostMessageW(hwnd(window), message, 0, place);
  }
}

fn click(window: i64, at: (i32, i32)) {
  for message in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP] {
    press(window, message, at);
  }
}

#[test]
fn on_screen_sign_can_be_pressed_and_dragged_and_takes_nothing_beside_it() {
  let _turn = turn();
  let ground = Ground::new(0);
  let windows = Windows::new();
  let used = windows.open(ground.work);
  let mut program = Program::ready(&[ground.both()]);
  program.begins(CLAUDE, "Claude Code");
  program.does(CLAUDE, uses(used));
  let sign = until("there is a sign", || program.signs().first().copied());
  let stands = place(sign).unwrap();
  let margin = ground.px(12.0);
  assert_eq!(
    (stands.left, stands.bottom),
    (ground.work.left + margin, ground.work.bottom - margin)
  );
  assert_eq!(stands.height(), ground.px(36.0));
  until("the frame is there", || {
    (program.marks_front_first().len() == 3).then_some(())
  });

  let marks = program.marks_front_first();
  assert_eq!(marks[0], sign, "it is before all others");
  assert!(marks[1..].iter().all(|mark| lets_through(*mark)));
  for mark in program.all_windows() {
    let mut hidden_from_pictures = 1;
    // SAFETY: both only ask, and the number outlives the call.
    let style = unsafe {
      GetWindowDisplayAffinity(hwnd(mark), &mut hidden_from_pictures);
      GetWindowLongPtrW(hwnd(mark), GWL_EXSTYLE) as u32
    };
    if !has_property(mark, WINDOW_PROPERTY) {
      continue;
    }
    assert_eq!(
      style & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE),
      WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE
    );
    assert_eq!(style & WS_EX_APPWINDOW, 0);
    assert_eq!(hidden_from_pictures, 0, "whoever looks on from afar sees it");
  }

  let middle = stands.top + stands.height() / 2;
  assert_eq!(window_at(stands.left + ground.px(60.0), middle), sign);
  let beside = [
    (stands.left + 1, stands.top + 1),
    (stands.right - 2, stands.bottom - 2),
    (stands.left + 40, stands.bottom + 6),
    (stands.right + 6, middle),
  ];
  for (x, y) in beside {
    let what = format!(
      "what lies beside it at {}, {} gets the press",
      x - stands.left,
      y - stands.top
    );
    until(&what, || (window_at(x, y) == used).then_some(()));
  }

  until("it is drawn", || {
    (Shot::of(sign).covers(ground.px(60.0), ground.px(18.0)) == 255).then_some(())
  });
  let on_stop = (stands.width() - ground.px(24.0), ground.px(18.0));
  let on_the_words = (ground.px(60.0), ground.px(18.0));
  click(sign, on_stop);
  assert_eq!(program.hears_more_than_alive(), Said::Stop { who: CLAUDE });
  click(sign, on_the_words);
  let shown = program.data.path().join("shown.txt");
  until("the chat is opened", || {
    fs::read_to_string(&shown).ok().filter(|shown| shown.ends_with('\n'))
  });
  assert_eq!(fs::read_to_string(&shown).unwrap().trim(), "simpleharness://chat/101");

  let under_it = Point {
    x: stands.left + ground.px(60.0),
    y: middle,
  };
  let to = |to| Act::Goes { window: used, to };
  let mut aside = Duration::MAX;
  let mut back = Duration::MAX;
  for _ in 0..5 {
    program.does(CLAUDE, to(under_it));
    let began = Instant::now();
    until("the press gets to what lies below", || {
      (window_at(under_it.x, under_it.y) == used).then_some(())
    });
    aside = aside.min(began.elapsed());
    program.does(CLAUDE, to(ground.at(800.0, 300.0)));
    let began = Instant::now();
    until("it is back", || (place(sign) == Some(stands)).then_some(()));
    back = back.min(began.elapsed());
  }
  // Both are a window of the program moved in answer to one order, so a busy computer slows both.
  assert!(aside <= back * 2, "{aside:?} to give way, {back:?} to come back");

  // The pointer stays over the same place of it, for it goes along.
  press(sign, WM_MOUSEMOVE, on_stop);
  press(sign, WM_LBUTTONDOWN, on_stop);
  let by = (ground.px(300.0), -ground.px(200.0));
  press(sign, WM_MOUSEMOVE, (on_stop.0 + by.0, on_stop.1 + by.1));
  let there = Area::at(stands.left + by.0, stands.top + by.1, stands.size());
  until("it has gone along", || (place(sign) == Some(there)).then_some(()));
  press(sign, WM_LBUTTONUP, on_stop);
  // The next word is not from the end of the drag.
  click(sign, on_the_words);
  until("the chat is opened again", || {
    (fs::read_to_string(&shown).ok()?.lines().count() == 2).then_some(())
  });
  assert_eq!(place(sign), Some(there));
  program.tell(&Order::Ends { who: CLAUDE });
  until("all of it has gone", || program.is_over().then_some(()));
  assert_eq!(program.next(Duration::from_secs(20)), Said::Alive);
  takes_no_focus(&program);
}

#[test]
fn on_screen_stop_is_pressed_where_it_was_before_the_sign_got_whole() {
  let _turn = turn();
  let ground = Ground::new(0);
  let windows = Windows::new();
  let used = windows.open(ground.area(300.0, 100.0, 600.0, 400.0));
  let mut program = Program::ready(&[ground.both()]);
  program.begins(CLAUDE, "Claude Code");
  program.does(CLAUDE, uses(used));
  let sign = until("there is a sign", || program.signs().first().copied());
  let whole = place(sign).unwrap();
  let small = until("it is small", || place(sign).filter(|now| now.width() < whole.width()));
  assert!(whole.holds(small));
  // The real pointer lies elsewhere, so it is something new that makes the sign whole here.
  program.does(CLAUDE, Act::Starts { app: "Paint".into() });
  until("it is whole again", || {
    place(sign).filter(|now| now.width() > small.width())
  });
  let was_stop = (small.width() - ground.px(24.0), ground.px(18.0));
  click(sign, was_stop);
  assert_eq!(program.hears_more_than_alive(), Said::Stop { who: CLAUDE });
  let shown = program.data.path().join("shown.txt");
  assert!(!shown.exists());
  sleep(Duration::from_secs(1));
  click(sign, was_stop);
  until("the words are pressed", || shown.exists().then_some(()));
}

#[test]
fn on_screen_two_monitors_and_two_programs_each_have_their_signs() {
  let _turn = turn();
  let grounds = [Ground::new(0), Ground::new(1)];
  let windows = Windows::new();
  let [one, two] = grounds
    .each_ref()
    .map(|ground| windows.open(ground.area(300.0, 100.0, 600.0, 400.0)));
  let both = grounds.each_ref().map(Ground::both);
  let mut program = Program::ready(&both);
  program.begins(CLAUDE, "Claude Code");
  program.does(CLAUDE, uses(one));
  program.awaits(place(one).unwrap().grown(grounds[0].px(4.0)));
  program.does(CLAUDE, uses(two));
  for ground in &grounds {
    let frame = program.awaits(ground.whole);
    until("it is before all others", || is_topmost(frame).then_some(()));
    assert!(lets_through(frame));
    assert!(
      has_property(frame, "NonRudeHWND"),
      "Explorer does not take it for a film"
    );
  }
  until("each has a sign", || (program.signs().len() == 2).then_some(()));
  assert!(program.mark_at(place(one).unwrap().grown(grounds[0].px(4.0))).is_none());

  // Another one of the same, as when two runners are at work.
  let mut other = Program::ready(&both);
  other.begins(CODEX, "Codex");
  other.does(CODEX, uses(one));
  until("the signs of both stand beside each other", || {
    let places = |program: &Program| program.signs().into_iter().filter_map(place).collect::<Vec<_>>();
    let (ours, theirs) = (places(&program), places(&other));
    let overlap = |one: &Area| theirs.iter().any(|other| one.common(*other).is_some());
    (ours.len() == 2 && theirs.len() == 1 && !ours.iter().any(overlap)).then_some(())
  });

  // Neither pushes the frame of the other away again and again.
  program.tell(&Order::Ends { who: CLAUDE });
  program.begins(CLAUDE, "Claude Code");
  program.does(CLAUDE, uses(one));
  let around = place(one).unwrap().grown(grounds[0].px(4.0));
  let frames = [program.awaits(around), other.awaits(around)];
  sleep(Duration::from_millis(600));
  let order = front_first_among(&[frames[0], frames[1], one]);
  assert_eq!(order[2], one);
  for _ in 0..30 {
    sleep(Duration::from_millis(20));
    assert_eq!(front_first_among(&order), order);
  }
}

/// `dev.py picture on_screen_is_drawn` keeps them. They are put together from pictures of single windows, for on the screen
/// nobody has seen anything.
#[test]
fn on_screen_is_drawn_over_the_windows_of_a_person() {
  let _turn = turn();
  let ground = Ground::new(0);
  let windows = Windows::new();
  let used = windows.open(ground.area(317.0, 130.0, 900.0, 560.0));
  let theirs = windows.open(ground.area(920.0, 90.0, 450.0, 600.0));
  let mut program = Program::ready(&[ground.both()]);
  let takes = |program: &Program, name: &str| {
    let mut all = program.marks_front_first();
    all.extend([used, theirs]);
    let colour = |window: i64| match window {
      window if window == used => Some([0xFC, 0xFC, 0xFA]),
      window if window == theirs => Some([0x19, 0x19, 0x18]),
      _ => None,
    };
    let all = front_first_among(&all)
      .into_iter()
      .map(|window| (window, colour(window)));
    let shot = monitor(ground.whole, [0x33, 0x33, 0x2F], &all.collect::<Vec<_>>());
    keep(&shot, &format!("on-screen-{name}"));
    shot
  };
  program.begins(CLAUDE, "Claude Code");
  program.begins(CODEX, "Codex");
  program.does(CLAUDE, uses(used));
  program.does(
    CLAUDE,
    Act::Goes {
      window: used,
      to: ground.at(640.0, 380.0),
    },
  );
  program.does(CODEX, Act::Starts { app: "Paint".into() });
  let frame = program.awaits(place(used).unwrap().grown(ground.px(4.0)));
  let is_drawn = |program: &Program| {
    let shots: Vec<Shot> = program.marks_front_first().into_iter().map(Shot::of).collect();
    let [codex, claude, _, _, cursor, frame] = &shots[..] else {
      return None;
    };
    let sign = |shot: &Shot| shot.covers(ground.px(60.0), ground.px(18.0)) == 255;
    let arrow = cursor.covers(ground.px(24.0), ground.px(24.0)) == 255;
    let line = frame.covers(ground.px(2.0), ground.px(300.0)) == 255;
    (sign(codex) && sign(claude) && arrow && line).then_some(())
  };
  until("all is drawn", || is_drawn(&program));
  let shot = takes(&program, "clicks");
  let inside = |logical: f32| ground.px(logical);
  assert_eq!(
    shot.at(inside(500.0), inside(300.0)),
    [0xFA, 0xFC, 0xFC, 255],
    "one sees through the frame"
  );
  let [blue, green, red, _] = shot.at(inside(315.0), inside(300.0));
  assert_eq!([red, green, blue], [0xD9, 0x77, 0x57], "it has the colour of the agent");
  assert_eq!(
    shot.at(inside(1000.0), inside(132.0)),
    [0x18, 0x19, 0x19, 255],
    "their window covers it"
  );

  program.tell(&Order::Asks {
    who: CLAUDE,
    what: Some(Asks::Yes),
  });
  program.tell(&Order::WaitsForTheMouse {
    who: CODEX,
    has: "Claude Code".into(),
  });
  until("the frame is faint", || {
    let covers = Shot::of(frame).covers(ground.px(2.0), ground.px(300.0));
    (1..200).contains(&covers).then_some(())
  });
  takes(&program, "asks");

  let dark = Shot::of(program.signs()[0]).at(ground.px(60.0), ground.px(6.0));
  program.is_light();
  until("the signs are light", || {
    let now = Shot::of(program.signs()[0]).at(ground.px(60.0), ground.px(6.0));
    (now[0] > 200 && now != dark).then_some(())
  });
  takes(&program, "light");
}
