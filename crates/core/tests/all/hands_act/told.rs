use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use simpleharness_core::hands::act::Event;
use simpleharness_core::hands::{Action, Aim, Button, Handle, Point, Target, Trouble, Way, Why, World};
use simpleharness_link::on_screen::{Act, Point as Exact, glide};
use windows::Win32::UI::WindowsAndMessaging::{IsIconic, SW_SHOWMINNOACTIVE, ShowWindow};
use windows::core::w;

use super::desk::MadeUpDesk;
use super::made::Made;
use super::own::{self, Own, ask, element, middle, place, text};
use super::{
  MULTILINE, Room, THEIR_POINT, child, click, done, key, named, near, persons, scroll, set, takes_only_real_input, why,
  write,
};
use crate::support::windows::{button, marks_as_showing_an_agent};

const SECRET: &str = "secret words";

fn exact(point: Point) -> Exact {
  Exact { x: point.x, y: point.y }
}

fn goes(window: Handle, to: Point) -> Act {
  Act::Goes {
    window: window.0 as i64,
    to: exact(to),
  }
}

fn presses(window: Handle, at: Point, number: u64) -> Act {
  Act::Presses {
    window: window.0 as i64,
    at: exact(at),
    number,
  }
}

fn types(window: Handle, at: Point) -> Act {
  Act::Types {
    window: window.0 as i64,
    at: Some(exact(at)),
  }
}

fn scrolls(window: Handle, at: Point) -> Act {
  Act::Scrolls {
    window: window.0 as i64,
    at: Some(exact(at)),
  }
}

fn drags(window: Handle, to: Point) -> Act {
  Act::Drags {
    window: window.0 as i64,
    way: vec![exact(to)],
    lasts: Duration::ZERO,
  }
}

impl Room {
  /// With the presses counted from 1, for their numbers only have to differ.
  fn told(&self) -> Vec<Act> {
    let mut last = None;
    let mut count = 0;
    let mut told = self.listening.told.take();
    for act in &mut told {
      if let Act::Presses { number, .. } = act {
        assert!(last.is_none_or(|last| last < *number));
        last = Some(*number);
        count += 1;
        *number = count;
      }
    }
    told
  }

  fn when_told(&self, happens: impl Fn(&Act) + 'static) {
    *self.listening.when_told.borrow_mut() = Some(Rc::new(happens));
  }

  fn once_it_would_wait(&self, happens: impl FnOnce() + 'static) {
    self.listening.is_watched.set(true);
    *self.listening.once_it_would_wait.borrow_mut() = Some(Box::new(happens));
  }

  fn focus(&self) -> Point {
    let place = self.window.place;
    Point {
      x: place.x + 50,
      y: place.y + 10,
    }
  }

  fn has_pressed_nothing(&self) {
    let sent = self.desk.sent().concat();
    assert!(!sent.contains(&Event::Down(Button::Left)), "{sent:?}");
    let told = self.told();
    let is_press = |act: &Act| matches!(act, Act::Presses { .. });
    assert!(!told.iter().any(is_press), "{told:?}");
  }
}

fn aim_far_below(window: Handle, child: Handle) -> Aim {
  let at = middle(child);
  Aim {
    is_in_sight: false,
    ..own::aim(window, Some(element(child)), Point { y: at.y + 5_000, ..at })
  }
}

#[test]
fn hands_tell_what_they_do_by_messages_before_they_do_it() {
  let own = Own::new(vec![
    child("line", w!("EDIT"), 0x80, 0),
    child("lines", w!("EDIT"), MULTILINE, 1),
    child("check", w!("BUTTON"), 0x3, 2),
  ]);
  let room = Room::new(own.handle);
  let [line, lines, check] = ["line", "lines", "check"].map(|name| own.child(name));
  room.world.watch(&room.window, move || {
    format!("{}/{}/{}", text(line), text(lines), ask(check, 0xF0, 0, 0))
  });
  let (window, focus) = (own.handle, room.focus());

  let twice = Action::Click {
    target: room.at(line),
    button: Button::Left,
    times: 2,
    keys: String::new(),
  };
  room.act(twice).unwrap();
  let at = middle(line);
  assert_eq!(
    room.told(),
    [goes(window, at), presses(window, at, 1), presses(window, at, 2)]
  );

  let then = Rc::new(RefCell::new(Vec::new()));
  let notes = then.clone();
  room.when_told(move |_| notes.borrow_mut().push(text(line)));
  room.act(write(SECRET)).unwrap();
  assert_eq!(room.told(), [goes(window, focus), types(window, focus), Act::Rests]);
  assert_eq!(then.take(), ["", "", SECRET]);
  // Each call has a cursor of its own to go from, so nobody is sure that it stands there already.
  let mut hand = room.hand();
  for said in ["end", "left"] {
    room.act_with(&mut *hand, key(said)).unwrap();
  }
  let types_there = [types(window, focus), Act::Rests];
  assert_eq!(
    room.told(),
    [&[goes(window, focus)][..], &types_there, &types_there].concat()
  );

  room.act_with(&mut *hand, Action::Press(room.control(check))).unwrap();
  room
    .act_with(&mut *hand, set(room.control(line), "other words"))
    .unwrap();
  room.act_with(&mut *hand, scroll(room.at(lines), 2)).unwrap();
  let (check, line, lines) = (middle(check), middle(line), own.child("lines"));
  assert_eq!(
    room.told(),
    [
      goes(window, check),
      presses(window, check, 1),
      goes(window, line),
      types(window, line),
      Act::Rests,
      goes(window, middle(lines)),
      scrolls(window, middle(lines)),
      Act::Rests,
    ]
  );

  let (start, end) = (near(lines, 2), near(lines, 250));
  let [from, to] = [start, end].map(|at| room.aims(own::aim(window, None, at)));
  room.act_with(&mut *hand, Action::Drag { from, to }).unwrap();
  let told = room.told();
  let [first, Act::Drags { way, lasts, .. }, Act::Rests] = &told[..] else {
    panic!("{told:?}");
  };
  assert_eq!(*first, goes(window, start));
  assert_eq!((way.first(), way.last()), (Some(&exact(start)), Some(&exact(end))));
  assert!(way.len() > 2 && *lasts == glide(exact(start).exact(), exact(end).exact()));

  // It is told where the window ends, and not over what lies below it.
  let check = own.child("check");
  let hidden = room.aims(aim_far_below(window, check));
  room.act_with(&mut *hand, Action::Press(hidden)).unwrap();
  let below = Point {
    x: middle(check).x,
    y: place(window).y + place(window).height - 1,
  };
  assert_eq!(room.told(), [goes(window, below), presses(window, below, 1)]);
  assert!(room.desk.sent().is_empty());
  drop(hand);
  assert_eq!(room.told(), []);
}

#[test]
fn hands_tell_what_they_do_by_a_control_only_if_it_is_done() {
  let made = Rc::new(Made::wpf());
  let handle = made.handles["window"];
  let room = Room::new(handle);
  let hears = made.clone();
  room.world.watch(&room.window, move || hears.said().len().to_string());
  let at = |name: &str| {
    let element = named(handle, name);
    // SAFETY: only calls of COM.
    let place = unsafe { element.CurrentBoundingRectangle() }.unwrap();
    let point = Point {
      x: (place.left + place.right) / 2,
      y: (place.top + place.bottom) / 2,
    };
    (room.aims(own::aim(handle, Some(element), point)), point)
  };
  let ((button, on_button), (field, on_field)) = (at("button"), at("field"));
  let mut hand = room.hand();
  let mut does = |action| room.act_with(&mut *hand, action);

  assert_eq!(does(Action::Press(button)), done(Way::Control, true));
  assert_eq!(room.told(), [goes(handle, on_button), presses(handle, on_button, 1)]);
  assert_eq!(does(set(field, "ab")), done(Way::Control, true));
  assert_eq!(
    room.told(),
    [goes(handle, on_field), types(handle, on_field), Act::Rests]
  );
  let nothing = why(does(Action::Press(field)));
  assert!(nothing.contains("nothing that can be pressed"), "{nothing}");
  assert_eq!(room.told(), []);
}

#[test]
fn hands_tell_when_they_have_the_mouse_and_wait_for_the_person() {
  let (own, room) = takes_only_real_input();
  let (window, draws, focus) = (own.handle, own.child("draws"), room.focus());
  let sent = Rc::new(RefCell::new(Vec::new()));
  let (notes, desk) = (sent.clone(), room.desk.clone());
  room.when_told(move |act| {
    if *act == Act::HasTheMouse(true) {
      notes.borrow_mut().push((desk.sent().len(), desk.brought().len()));
    }
  });
  room.desk.person_is_busy_when_asked_next();
  let mut hand = room.hand();
  room.act_with(&mut *hand, click(room.at(draws))).unwrap();
  let at = middle(draws);
  assert_eq!(
    room.told(),
    [
      goes(window, at),
      Act::WaitsForThePerson(true),
      Act::WaitsForThePerson(false),
      Act::HasTheMouse(true),
      presses(window, at, 1),
    ]
  );
  assert_eq!(sent.take(), [(0, 0)]);

  room.act_with(&mut *hand, scroll(room.at(draws), 3)).unwrap();
  assert_eq!(room.told(), [scrolls(window, at), Act::Rests]);
  room.act_with(&mut *hand, write(SECRET)).unwrap();
  room.act_with(&mut *hand, key("ctrl+s")).unwrap();
  let types_there = [types(window, focus), Act::Rests];
  assert_eq!(
    room.told(),
    [&[goes(window, focus)][..], &types_there, &types_there].concat()
  );

  let (action, start, end) = super::drag(&own, &room);
  room.act_with(&mut *hand, action).unwrap();
  let told = room.told();
  assert_eq!(told[..2], [goes(window, start), drags(window, start)]);
  assert_eq!(told[told.len() - 2..], [drags(window, end), Act::Rests]);
  let steps = &told[1..told.len() - 1];
  assert!(
    steps.len() > 2
      && steps
        .iter()
        .all(|act| matches!(act, Act::Drags { way, .. } if way.len() == 1))
  );

  room.desk.person_types_without_a_pause();
  assert!(why(room.act_with(&mut *hand, click(room.at(draws)))).contains("The user is using"));
  assert_eq!(
    room.told(),
    [
      goes(window, at),
      Act::WaitsForThePerson(true),
      Act::WaitsForThePerson(false)
    ]
  );
  drop(hand);
  assert_eq!(room.told(), [Act::HasTheMouse(false)]);
}

#[test]
fn hands_tell_that_they_go_on_in_another_field() {
  let (own, room) = takes_only_real_input();
  room.desk.does_not_say_what_has_the_focus_in(own.child("draws"));
  room.world.comes_below(&room.window, button("next"));
  let (world, window) = (room.world.clone(), room.window.clone());
  room.desk.when_sent(move |_, count| {
    if count == 2 {
      world.leads_on(&window);
    }
  });
  room.act(write("a\nb")).unwrap();
  let focus = room.focus();
  let next = Point {
    y: focus.y + 20,
    ..focus
  };
  let told = room.told();
  let typed: Vec<_> = told
    .iter()
    .filter(|act| matches!(act, Act::Types { .. } | Act::Rests))
    .collect();
  assert_eq!(
    typed,
    [&types(own.handle, focus), &types(own.handle, next), &Act::Rests]
  );
}

#[test]
fn hands_tell_nothing_that_is_written_or_stands_in_a_window() {
  let own = Own::new(vec![
    child("line", w!("EDIT"), 0x80, 0),
    child("check", w!("BUTTON"), 0x3, 1),
  ]);
  let room = Room::new(own.handle);
  let (line, check) = (own.child("line"), own.child("check"));
  room.world.watch(&room.window, move || text(line));
  for action in [
    click(room.at(line)),
    write(SECRET),
    key("end"),
    set(room.control(line), SECRET),
    Action::Press(room.control(check)),
  ] {
    room.act(action).unwrap();
  }
  let (_own, real) = takes_only_real_input();
  real.act(write(SECRET)).unwrap();
  real.act(key("ctrl+shift+s")).unwrap();
  for room in [room, real] {
    let told = room.told();
    assert!(told.len() > 4);
    let told = serde_json::to_string(&told).unwrap().to_lowercase();
    for word in ["secret", "plans", "words", "notes", "focus", "ctrl", "end"] {
      assert!(!told.contains(word), "{word}: {told}");
    }
  }
}

type Meanwhile = fn(&Room);
type IsRight = fn(&Trouble) -> bool;

#[test]
fn hands_do_nothing_where_something_has_changed_while_their_cursor_was_on_its_way() {
  let changes: [(Meanwhile, IsRight); 7] = [
    (|room| room.world.closes(&room.window), |why| *why == Trouble::Closed),
    (
      |room| room.world.removes(&room.window, "focus"),
      |why| *why == Trouble::Changed,
    ),
    (
      |room| room.world.hangs(&room.app),
      |why| matches!(why, Trouble::Hangs { .. }),
    ),
    (
      |room| room.desk.covers(persons()),
      |why| why.to_string().contains("another app"),
    ),
    (
      |room| room.desk.person_types_without_a_pause(),
      |why| why.to_string().contains("The user is using"),
    ),
    (
      |room| room.call.stop.now(Why::Esc),
      |why| *why == Trouble::Stopped(Why::Esc),
    ),
    (
      |room| {
        room
          .desk
          .refuses(Trouble::Refused("The screen is locked, so no app can be used.".into()))
      },
      |why| why.to_string().contains("locked"),
    ),
  ];
  for (changes, is_right) in changes {
    let (_own, room) = takes_only_real_input();
    let room = Rc::new(room);
    let seen = room.world.look().unwrap().mark(&room.window).unwrap();
    let at = Point { x: 10, y: 10 };
    let meanwhile = room.clone();
    room.once_it_would_wait(move || changes(&meanwhile));
    let went = room.act(click(Target::Point { at, seen }));
    assert!(went.as_ref().is_err_and(is_right), "{went:?}");
    room.has_pressed_nothing();
    assert_eq!(room.desk.is_at(), THEIR_POINT);
  }
}

#[test]
fn hands_go_after_what_has_moved_while_their_cursor_was_on_its_way() {
  let checks = || {
    vec![
      child("first", w!("BUTTON"), 0x3, 0),
      child("second", w!("BUTTON"), 0x3, 1),
    ]
  };
  let own = Own::new(checks());
  let room = Room::new(own.handle);
  let [first, second] = ["first", "second"].map(|name| own.child(name));
  let states = move || [first, second].map(|check| ask(check, 0xF0, 0, 0));
  room.world.watch(&room.window, move || format!("{:?}", states()));
  let target = room.at(first);
  let Target::Control(number) = target else {
    panic!("{target:?}");
  };
  let (world, window) = (room.world.clone(), own.handle);
  room.once_it_would_wait(move || world.aims(number, own::aim(window, None, middle(second))));
  assert_eq!(room.act(click(target)), done(Way::Message, true));
  assert_eq!(states(), [0, 1]);
  let at = middle(second);
  assert_eq!(
    room.told(),
    [goes(window, middle(first)), goes(window, at), presses(window, at, 1)]
  );

  // The window goes away and comes back, as it does before each action.
  let target = room.at(first);
  room.once_it_would_wait(move || {
    // SAFETY: the window is of this test.
    let _ = unsafe { ShowWindow(window.into(), SW_SHOWMINNOACTIVE) };
  });
  assert_eq!(room.act(click(target)), done(Way::Message, true));
  // SAFETY: it only asks.
  assert!(!unsafe { IsIconic(window.into()) }.as_bool());
  assert_eq!(states(), [1, 1]);
}

fn is_covered_by_a_sign(desk: &MadeUpDesk, for_a_while: bool) -> Own {
  let sign = Own::new(Vec::new());
  marks_as_showing_an_agent(sign.handle);
  match for_a_while {
    true => desk.is_covered_for(Duration::from_millis(100), sign.handle),
    false => desk.covers(sign.handle),
  }
  sign
}

#[test]
fn hands_wait_until_their_sign_has_gone_from_a_place_but_not_for_long() {
  let (own, room) = takes_only_real_input();
  let draws = own.child("draws");
  let _sign = is_covered_by_a_sign(&room.desk, true);
  assert_eq!(room.act(click(room.at(draws))), done(Way::Real, true));

  let (own, room) = takes_only_real_input();
  let _sign = is_covered_by_a_sign(&room.desk, false);
  let began = Instant::now();
  let covered = why(room.act(click(room.at(own.child("draws")))));
  assert!(covered.contains("another app"), "{covered}");
  assert!(began.elapsed() >= Duration::from_millis(300));
  room.has_pressed_nothing();

  let made = Rc::new(Made::forms());
  let room = Room::new(made.handles["form"]);
  let hears = made.clone();
  room.world.watch(&room.window, move || hears.said().len().to_string());
  let _sign = is_covered_by_a_sign(&room.desk, true);
  let button = room.at(made.handles["button"]);
  assert_eq!(room.act(click(button)), done(Way::Message, true));
  made.says("clicked");
}

#[test]
fn hands_drag_to_a_place_where_their_sign_lies() {
  let (own, room) = takes_only_real_input();
  let sign = Own::new(Vec::new());
  marks_as_showing_an_agent(sign.handle);
  let (action, _, end) = super::drag(&own, &room);
  let lies_there = move |desk: &MadeUpDesk, does: bool| desk.covers_only(does.then_some((end, sign.handle)));
  lies_there(&room.desk, true);
  let desk = room.desk.clone();
  // It comes back as soon as the cursor is elsewhere.
  room.when_told(move |act| match act {
    Act::Goes { to, .. } => lies_there(&desk, *to != exact(end)),
    Act::Drags { way, .. } => lies_there(&desk, way[0] != exact(end)),
    _ => {}
  });
  assert_eq!(room.act(action), done(Way::Real, true));
  let sent = room.desk.sent().concat();
  let up = sent.iter().position(|event| *event == Event::Up(Button::Left)).unwrap();
  assert_eq!(sent[up - 1], Event::Move(end));
}

#[test]
fn hands_do_not_wait_for_a_cursor_that_jumps() {
  let (own, room) = takes_only_real_input();
  let draws = own.child("draws");
  room.once_it_would_wait(|| {});
  room.desk.turns_the_animations_off();
  room.act(click(room.at(draws))).unwrap();
  assert!(room.listening.once_it_would_wait.borrow().is_some());
}

#[test]
fn hands_aim_again_if_the_screen_goes_away_before_the_pointer_moves() {
  let (own, room) = takes_only_real_input();
  let draws = own.child("draws");
  let target = room.at(draws);
  let Target::Control(number) = target else {
    unreachable!()
  };
  let mut moved = middle(draws);
  moved.x += 4;
  let new = own::aim(own.handle, None, moved);
  let (world, desk) = (room.world.clone(), room.desk.clone());
  let listening = Rc::downgrade(&room.listening);
  room.when_told(move |act| {
    if *act == Act::HasTheMouse(true) {
      let (world, desk, new) = (world.clone(), desk.clone(), new.clone());
      let lost = Cell::new(true);
      *listening.upgrade().unwrap().is_unseen.borrow_mut() = Some(Box::new(move || {
        if lost.replace(false) {
          assert!(desk.sent().is_empty());
          world.aims(number, new.clone());
          return true;
        }
        false
      }));
    }
  });
  room.act(click(target)).unwrap();
  assert_eq!(room.desk.sent()[0], [Event::Move(moved)]);
}

#[test]
fn hands_do_nothing_while_nobody_sees_it() {
  const TIMES: usize = 5;
  let made = Rc::new(Made::forms());
  let has_clicked = |made: &Made| made.said().iter().any(|line| line == "clicked");
  let by_message = Room::new(made.handles["form"]);
  let hears = made.clone();
  by_message
    .world
    .watch(&by_message.window, move || hears.said().len().to_string());
  let button = click(by_message.at(made.handles["button"]));
  let (own, by_mouse) = takes_only_real_input();
  let draws = click(by_mouse.at(own.child("draws")));
  // The mouse first, for of the window with the button nobody can take back what it has said.
  for (room, action) in [(by_mouse, draws), (by_message, button)] {
    let (desk, listening, made) = (room.desk.clone(), Rc::downgrade(&room.listening), made.clone());
    let asked = Cell::new(0);
    *room.listening.is_unseen.borrow_mut() = Some(Box::new(move || {
      asked.set(asked.get() + 1);
      let is_unseen = asked.get() <= TIMES;
      if is_unseen {
        assert!(desk.sent().is_empty() && !has_clicked(&made));
        assert!(listening.upgrade().unwrap().told.borrow().is_empty());
      }
      is_unseen
    }));
    room.act(action).unwrap();
  }
  made.says("clicked");
}

#[test]
fn hands_let_go_of_what_they_drag_once_nobody_sees_it() {
  let (own, room) = takes_only_real_input();
  let (action, start, _) = super::drag(&own, &room);
  let desk = room.desk.clone();
  let holds = move || {
    let sent = desk.sent().concat();
    sent.contains(&Event::Down(Button::Left)) && !sent.contains(&Event::Up(Button::Left))
  };
  *room.listening.is_unseen.borrow_mut() = Some(Box::new(holds));
  let refused = why(room.act(action));
  assert!(refused.contains("let go where it was taken"), "{refused}");
  let sent = room.desk.sent();
  assert!(
    sent.contains(&vec![Event::Move(start), Event::Up(Button::Left)]),
    "{sent:?}"
  );
}

#[test]
fn hands_that_nobody_sees_hear_a_stop() {
  let (own, room) = takes_only_real_input();
  let stop = room.call.stop.clone();
  *room.listening.is_unseen.borrow_mut() = Some(Box::new(move || {
    stop.now(Why::Gone);
    true
  }));
  let went = room.act(click(room.at(own.child("draws"))));
  assert_eq!(went, Err(Trouble::Stopped(Why::Gone)));
  room.has_pressed_nothing();
}
