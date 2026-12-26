//! On the real desk, so these take the screen, the mouse and the keyboard for some seconds. Only for a computer that nobody
//! uses meanwhile.

use std::thread;
use std::time::{Duration, Instant};

use simpleharness_core::hands::act::begin;
use simpleharness_core::hands::{Action, App, Handle, Point, Program, Trouble, Way, Why};
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::{
  INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
  MOUSEEVENTF_MOVE, MOUSEINPUT, SendInput, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetForegroundWindow, SetCursorPos, SetForegroundWindow};
use windows::core::w;

use super::own::{Ends, FIELD, Own, ask, disables, middle, of_apps, text};
use super::{Finds, Room, child, click, done, key, write};

const LINE: &str =
  "Zwölf Boxkämpfer jagen Viktor quer über den Sylter Deich. 😀 The quick brown fox jumps over the lazy dog.";
const SCROLLS_ALONG: u32 = 0x80;

fn front() -> Handle {
  // SAFETY: it only asks.
  unsafe { GetForegroundWindow() }.into()
}

fn pointer() -> Point {
  let mut at = POINT::default();
  // SAFETY: `at` lives until it returns.
  unsafe { GetCursorPos(&mut at) }.unwrap();
  Point { x: at.x, y: at.y }
}

fn send_as_the_person(inputs: &[INPUT]) {
  // SAFETY: it is told how large one of them is.
  let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
  assert_eq!(sent as usize, inputs.len());
}

fn click_as_the_person() {
  let button = |flags| INPUT {
    r#type: INPUT_MOUSE,
    Anonymous: INPUT_0 {
      mi: MOUSEINPUT {
        dwFlags: flags,
        ..Default::default()
      },
    },
  };
  send_as_the_person(&[button(MOUSEEVENTF_LEFTDOWN), button(MOUSEEVENTF_LEFTUP)]);
}

fn click_there_as_the_person(window: Handle) {
  let at = middle(window);
  // SAFETY: it only moves the pointer.
  unsafe { SetCursorPos(at.x, at.y) }.unwrap();
  click_as_the_person();
}

#[track_caller]
fn is_soon_in_front(window: Handle) {
  let ends = Instant::now() + Duration::from_secs(5);
  while front() != window {
    assert!(Instant::now() < ends);
    thread::yield_now();
  }
}

fn when_written(field: Handle, signs: usize, does: impl FnOnce() + Send + 'static) -> thread::JoinHandle<()> {
  thread::spawn(move || {
    let ends = Instant::now() + Duration::from_secs(30);
    while text(field).chars().count() < signs && Instant::now() < ends {
      thread::yield_now();
    }
    does();
  })
}

#[test]
#[ignore = "it takes the mouse and keyboard of this computer"]
fn live_hands_use_the_real_mouse_and_keyboard_and_give_them_back() {
  let own = Own::shown(vec![
    child("other", w!("EDIT"), 0, 0),
    child("field", FIELD, SCROLLS_ALONG, 1),
  ]);
  let room = Room::new(own.handle);
  let field = own.child("field");
  room.world.watch(&room.window, move || text(field));
  let before = (front(), pointer());

  let mut hand = begin(&room.call).unwrap();
  let clicked = room.act_with(&mut *hand, click(room.at(field))).unwrap();
  assert_eq!(
    (clicked.way, front(), pointer()),
    (Way::Real, own.handle, middle(field))
  );
  assert_eq!(room.act_with(&mut *hand, write(LINE)), done(Way::Real, true));
  assert_eq!(text(field), LINE);
  assert_eq!(room.act_with(&mut *hand, key("shift+home")).unwrap().way, Way::Real);
  let selected = ask(field, 0xB0, 0, 0);
  assert_eq!(
    (selected & 0xffff, selected >> 16),
    (0, LINE.encode_utf16().count() as isize)
  );
  assert_eq!(room.act_with(&mut *hand, key("delete")), done(Way::Real, true));
  assert_eq!(text(field), "");
  drop(hand);
  assert_eq!((front(), pointer()), before);
}

#[test]
#[ignore = "it takes the mouse and keyboard of this computer"]
fn live_hands_give_way_to_the_person_and_end_when_they_press_esc() {
  let own = Own::shown(vec![child("field", FIELD, SCROLLS_ALONG, 0)]);
  let room = Room::new(own.handle);
  let field = own.child("field");
  room.world.watch(&room.window, move || text(field));
  let mut hand = begin(&room.call).unwrap();
  room.act_with(&mut *hand, click(room.at(field))).unwrap();

  let moves = when_written(field, 20, || {
    let mi = MOUSEINPUT {
      dx: 1,
      dwFlags: MOUSEEVENTF_MOVE,
      ..Default::default()
    };
    send_as_the_person(&[INPUT {
      r#type: INPUT_MOUSE,
      Anonymous: INPUT_0 { mi },
    }]);
  });
  let began = Instant::now();
  assert_eq!(room.act_with(&mut *hand, write(LINE)), done(Way::Real, true));
  moves.join().unwrap();
  assert!(began.elapsed() >= Duration::from_millis(1500));
  assert_eq!(text(field), LINE);

  let presses = when_written(field, LINE.chars().count() + 20, || {
    let esc = |flags| INPUT {
      r#type: INPUT_KEYBOARD,
      Anonymous: INPUT_0 {
        ki: KEYBDINPUT {
          wVk: VK_ESCAPE,
          dwFlags: flags,
          ..Default::default()
        },
      },
    };
    send_as_the_person(&[esc(Default::default()), esc(KEYEVENTF_KEYUP)]);
  });
  let stopped = room.act_with(&mut *hand, write(&LINE.repeat(3)));
  presses.join().unwrap();
  assert_eq!(stopped, Err(Trouble::Stopped(Why::Esc)));
  assert!(text(field).len() < LINE.len() * 4);
}

#[test]
#[ignore = "it takes the mouse and keyboard of this computer"]
fn live_hands_leave_the_person_in_a_window_that_they_have_clicked() {
  let own = Own::shown(vec![child("field", FIELD, SCROLLS_ALONG, 0)]);
  let room = Room::new(own.handle);
  let field = own.child("field");
  room.world.watch(&room.window, move || text(field));
  let mut hand = begin(&room.call).unwrap();
  room.act_with(&mut *hand, click(room.at(field))).unwrap();

  let clicks = when_written(field, 20, click_as_the_person);
  room.act_with(&mut *hand, write(LINE)).unwrap();
  clicks.join().unwrap();
  let at = pointer();
  drop(hand);
  assert_eq!((front(), pointer()), (own.handle, at));
}

/// Only here can be seen whether Windows tells us of each window when it comes, and not first at the next action.
#[test]
#[ignore = "it takes the mouse and keyboard of this computer"]
fn live_hands_know_where_the_person_was_before_an_app_came_over_it() {
  let longer_than_a_click_counts = Duration::from_millis(1500);
  let own = Own::shown(vec![child("check", w!("BUTTON"), 0x3, 0)]);
  let third = Own::shown_at((1000, 200), Vec::new());
  let room = Room::new(own.handle);
  let check = own.child("check");
  room
    .world
    .watch(&room.window, move || ask(check, 0xF0, 0, 0).to_string());
  let press = Action::Press(room.control(check));
  let mut hand = begin(&room.call).unwrap();
  room.act_with(&mut *hand, press.clone()).unwrap();

  click_there_as_the_person(third.handle);
  is_soon_in_front(third.handle);
  thread::sleep(longer_than_a_click_counts);
  // SAFETY: the window is of this test.
  let _ = unsafe { SetForegroundWindow(own.handle.into()) };
  is_soon_in_front(own.handle);
  thread::sleep(longer_than_a_click_counts);
  room.act_with(&mut *hand, press.clone()).unwrap();
  is_soon_in_front(third.handle);

  // What they open themselves stays, however late the next action is.
  click_as_the_person();
  // SAFETY: as above.
  let _ = unsafe { SetForegroundWindow(own.handle.into()) };
  is_soon_in_front(own.handle);
  thread::sleep(longer_than_a_click_counts);
  room.act_with(&mut *hand, press).unwrap();
  drop(hand);
  assert_eq!(front(), own.handle);
}

/// Only here can be seen whether Windows brings the dialog when the person clicks on the window that waits for it.
#[test]
#[ignore = "it takes the mouse and keyboard of this computer"]
fn live_hands_leave_a_dialog_that_the_person_has_clicked_on_the_window_of() {
  let own = Own::shown(Vec::new());
  let third = Own::shown_at((1000, 200), Vec::new());
  let dialog = Own::dialog_shown_at((200, 950), own.handle, vec![child("check", w!("BUTTON"), 0x3, 0)]);
  disables(own.handle);
  let room = Room::new(dialog.handle);
  let check = dialog.child("check");
  room
    .world
    .watch(&room.window, move || ask(check, 0xF0, 0, 0).to_string());
  let press = Action::Press(room.control(check));
  click_there_as_the_person(third.handle);
  is_soon_in_front(third.handle);
  let mut hand = begin(&room.call).unwrap();
  room.act_with(&mut *hand, press.clone()).unwrap();

  click_there_as_the_person(own.handle);
  is_soon_in_front(dialog.handle);
  room.act_with(&mut *hand, press).unwrap();
  drop(hand);
  assert_eq!(front(), dialog.handle);
}

/// The calculator comes with Windows, and opens another window however many there are.
#[test]
#[ignore = "it opens an app on the screen of this computer"]
fn live_hands_start_an_app_from_the_store() {
  let own = Own::new(Vec::new());
  let room = Room::new(own.handle);
  let calculator = App {
    name: "Calculator".into(),
    program: Program::AppId("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".into()),
    signer: None,
  };
  let calculator = room.call.app(calculator).unwrap();
  let (before, in_front) = (of_apps(), front());
  let mut look = Finds {
    world: room.world.clone(),
    finds: Box::new(move || of_apps().into_iter().find(|window| !before.contains(window))),
    when_watched: Box::new(|_| {}),
  };
  let mut hand = begin(&room.call).unwrap();
  let started = hand.start(&mut look, &calculator);
  let _ends = (look.finds)().map(Ends);
  assert_eq!(started, Ok(()));
  drop(hand);
  assert_eq!(front(), in_front);
}
