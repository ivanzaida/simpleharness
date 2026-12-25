//! They show windows on the screen of whoever works here, and some take the mouse for a few seconds. So they are run only while
//! the PC is free, one after the other: `all-*.exe live_on_screen --ignored` in `target/debug/deps`.

use std::env;
use std::fs;
use std::os::windows::io::AsRawHandle;
use std::process::Command;
use std::thread::sleep;
use std::time::Duration;

use simpleharness::on_screen::desktop::Desktop;
use simpleharness::on_screen::opens::by_explorer;
use simpleharness::on_screen::order::is_topmost;
use simpleharness::on_screen::place::{Area, Monitor};
use simpleharness_link::on_screen::{Act, Asks, Order, Point, Said};
use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
use windows::Win32::UI::Input::KeyboardAndMouse::{
  INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, MOUSE_EVENT_FLAGS,
  MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEINPUT, SendInput, VK_LWIN,
};
use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::System::JobObjects::{
  AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
  JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
  GetCursorPos, GetForegroundWindow, SW_MAXIMIZE, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE, SetCursorPos,
};

use super::camera::Shot;
use super::program::{Program, turn, uses};
use super::windows::{
  Windows, in_real_pixels, lies_right_above, move_to, paint, place, show, show_in_front_without_the_focus,
  times_pressed, until, window_at,
};

const CLAUDE: u64 = 1;
const CODEX: u64 = 2;
const LOOK: Duration = Duration::from_millis(700);
const WHITE: [u8; 3] = [0xFC, 0xFC, 0xFA];
const DARK: [u8; 3] = [0x19, 0x19, 0x18];
const OF_CLAUDE: [u8; 3] = [0xD9, 0x77, 0x57];

fn monitors() -> Vec<Monitor> {
  in_real_pixels();
  Desktop::default().look(&[], false).monitors
}

fn on(monitor: &Monitor, x: f32, y: f32, width: f32, height: f32) -> Area {
  let size = (monitor.px(width), monitor.px(height));
  Area::at(
    monitor.work.left + monitor.px(x),
    monitor.work.top + monitor.px(y),
    size,
  )
}

fn open_without_the_focus(windows: &Windows, place: Area, colour: [u8; 3]) -> i64 {
  let window = windows.open(place);
  windows.does(move || paint(window, colour));
  show_in_front_without_the_focus(window);
  window
}

fn front() -> i64 {
  // SAFETY: it only asks.
  unsafe { GetForegroundWindow() as i64 }
}

fn colour_at(x: i32, y: i32) -> [u8; 3] {
  in_real_pixels();
  // SAFETY: what is taken is given back.
  let colour = unsafe {
    let screen = GetDC(None);
    let colour = GetPixel(screen, x, y);
    ReleaseDC(None, screen);
    colour.0
  };
  let [red, green, blue, _] = colour.to_le_bytes();
  [red, green, blue]
}

#[track_caller]
fn is_soon(what: &str, colour: [u8; 3], (x, y): (i32, i32)) {
  until(what, || (colour_at(x, y) == colour).then_some(()));
}

fn sends(input: INPUT) {
  // SAFETY: the input outlives the call.
  unsafe {
    SendInput(&[input], size_of::<INPUT>() as i32);
  }
}

fn mouse(does: MOUSE_EVENT_FLAGS) {
  sends(INPUT {
    r#type: INPUT_MOUSE,
    Anonymous: INPUT_0 {
      mi: MOUSEINPUT {
        dwFlags: does,
        ..Default::default()
      },
    },
  });
}

struct BorrowedPointer(POINT);

impl BorrowedPointer {
  fn take() -> Self {
    in_real_pixels();
    let mut at = POINT::default();
    // SAFETY: `at` outlives the call.
    unsafe {
      GetCursorPos(&mut at);
    }
    Self(at)
  }

  fn goes(&self, x: i32, y: i32) {
    // SAFETY: it only moves the pointer.
    unsafe {
      SetCursorPos(x, y);
    }
    sleep(Duration::from_millis(50));
  }

  #[track_caller]
  fn clicks(&self, x: i32, y: i32, expected: i64) {
    self.goes(x, y);
    assert_eq!(
      window_at(x, y),
      expected,
      "something else lies there, so nothing is pressed"
    );
    mouse(MOUSEEVENTF_LEFTDOWN);
    sleep(Duration::from_millis(30));
    mouse(MOUSEEVENTF_LEFTUP);
    sleep(Duration::from_millis(100));
  }
}

impl Drop for BorrowedPointer {
  fn drop(&mut self) {
    mouse(MOUSEEVENTF_LEFTUP);
    self.goes(self.0.x, self.0.y);
  }
}

#[test]
#[ignore = "shows windows on the screen for some seconds"]
fn live_on_screen_frame_and_cursor_lie_under_what_covers_their_window() {
  let _turn = turn();
  let windows = Windows::new();
  let monitor = monitors()[0];
  let before = front();
  let used = open_without_the_focus(&windows, on(&monitor, 300.0, 120.0, 600.0, 400.0), WHITE);
  let mut program = Program::ready_on_the_real_screen();
  program.begins(CLAUDE, "Claude Code");
  program.does(CLAUDE, uses(used));
  let stands = place(used).unwrap();
  let line = monitor.px(4.0);
  let frame = program.awaits(stands.grown(line));
  let to = Point {
    x: stands.right - monitor.px(120.0),
    y: stands.top + monitor.px(200.0),
  };
  program.does(CLAUDE, Act::Goes { window: used, to });
  let on_the_line = (stands.left - line / 2, stands.top + monitor.px(200.0));
  is_soon("the frame has the colour of the agent", OF_CLAUDE, on_the_line);
  assert_eq!(
    colour_at(stands.left + 40, stands.top + 40),
    WHITE,
    "one sees through it"
  );
  let in_the_arrow = (to.x + monitor.px(4.0), to.y + monitor.px(4.0));
  until("the cursor is there", || {
    (colour_at(in_the_arrow.0, in_the_arrow.1) != WHITE).then_some(())
  });
  assert!(lies_right_above(frame, used) && !is_topmost(frame));
  assert!(
    Shot::printed(used).is_all(WHITE),
    "none of it is in the picture that an agent takes"
  );
  sleep(LOOK);

  let theirs = open_without_the_focus(&windows, on(&monitor, 650.0, 80.0, 500.0, 300.0), DARK);
  is_soon("their window covers the cursor", DARK, in_the_arrow);
  let on_the_upper_line = (stands.left + monitor.px(400.0), stands.top - line / 2);
  is_soon("and the frame", DARK, on_the_upper_line);
  assert_eq!(colour_at(on_the_line.0, on_the_line.1), OF_CLAUDE);
  sleep(LOOK);
  windows.close(theirs);
  is_soon("the frame is seen again", OF_CLAUDE, on_the_upper_line);

  windows.does(move || show(used, SW_SHOWMINNOACTIVE));
  until("the frame goes with a window that is minimised", || {
    (program.marks_front_first().len() == 2).then_some(())
  });
  windows.does(move || show(used, SW_SHOWNOACTIVATE));
  program.awaits(stands.grown(line));
  sleep(LOOK);
  windows.does(move || show(used, SW_MAXIMIZE));
  let inside = until("it lies inside of one that is maximised", || {
    let all = [monitor.work, monitor.whole];
    all.into_iter().find(|room| program.mark_at(*room).is_some())
  });
  is_soon(
    "its line is seen there",
    OF_CLAUDE,
    (inside.left + line / 2, inside.top + monitor.px(300.0)),
  );
  sleep(LOOK);
  assert_eq!(front(), before, "the focus stays where it was");
}

#[test]
#[ignore = "moves the mouse and clicks on windows of its own"]
fn live_on_screen_sign_is_whole_under_the_pointer_and_takes_only_its_own_clicks() {
  let _turn = turn();
  let windows = Windows::new();
  let monitor = monitors()[0];
  let pointer = BorrowedPointer::take();
  // Under the whole of the sign, so that no click can go to anybody else.
  let below = monitor.work.height() as f32 / monitor.scale - 260.0;
  let used = open_without_the_focus(&windows, on(&monitor, 0.0, below, 700.0, 260.0), WHITE);
  let before = front();
  let mut program = Program::ready_on_the_real_screen();
  program.begins(CLAUDE, "Claude Code");
  program.does(CLAUDE, uses(used));
  let sign = until("there is a sign", || program.signs().first().copied());
  let whole = place(sign).unwrap();
  let middle = whole.top + whole.height() / 2;
  pointer.goes(whole.left + monitor.px(400.0), whole.top - monitor.px(100.0));
  until("it is small", || place(sign).filter(|now| now.width() < whole.width()));
  sleep(LOOK);
  pointer.goes(whole.left + monitor.px(20.0), middle);
  until("it is whole", || (place(sign) == Some(whole)).then_some(()));
  let name = until("the name of the chat stands above it", || {
    let marks = program.marks_front_first().into_iter().filter_map(place);
    marks.into_iter().find(|place| place.height() == monitor.px(23.0))
  });
  assert!(name.bottom <= whole.top && name.left == whole.left);
  sleep(LOOK);

  let clicked = times_pressed(used);
  pointer.clicks(whole.left + 1, whole.top + 1, used);
  pointer.clicks(whole.right + monitor.px(4.0), middle, used);
  assert_eq!(
    times_pressed(used),
    clicked + 2,
    "beside the pill they reach what lies there"
  );
  let small = until("it is small again", || {
    place(sign).filter(|now| now.width() < whole.width())
  });
  for on_stop in [small, whole].map(|sign| sign.right - monitor.px(24.0)) {
    pointer.clicks(on_stop, middle, sign);
    assert_eq!(program.hears_more_than_alive(), Said::Stop { who: CLAUDE });
    assert_eq!(place(sign), Some(whole));
  }
  assert_eq!(times_pressed(used), clicked + 2);

  let to = Point {
    x: whole.left + monitor.px(450.0),
    y: whole.top - monitor.px(120.0),
  };
  program.does(CLAUDE, Act::Goes { window: used, to });
  sleep(Duration::from_millis(400));
  pointer.clicks(to.x + monitor.px(4.0), to.y + monitor.px(4.0), used);
  assert_eq!(times_pressed(used), clicked + 3);
  assert_eq!(front(), before, "none of the clicks has taken the focus");
}

#[test]
#[ignore = "drags the sign with the mouse"]
fn live_on_screen_sign_can_be_dragged() {
  let _turn = turn();
  let windows = Windows::new();
  let monitor = monitors()[0];
  let pointer = BorrowedPointer::take();
  let used = open_without_the_focus(&windows, on(&monitor, 300.0, 120.0, 600.0, 400.0), WHITE);
  let mut program = Program::ready_on_the_real_screen();
  program.begins(CLAUDE, "Claude Code");
  program.does(CLAUDE, uses(used));
  let sign = until("there is a sign", || program.signs().first().copied());
  let from = place(sign).unwrap();
  let (x, y) = (from.left + monitor.px(60.0), from.top + from.height() / 2);
  pointer.goes(x, y);
  assert_eq!(
    window_at(x, y),
    sign,
    "something else lies there, so nothing is pressed"
  );
  mouse(MOUSEEVENTF_LEFTDOWN);
  let by = (monitor.px(500.0), -monitor.px(300.0));
  for step in 1..=40 {
    pointer.goes(x + by.0 * step / 40, y + by.1 * step / 40);
  }
  let there = Area::at(from.left + by.0, from.top + by.1, from.size());
  until("it has gone along", || (place(sign) == Some(there)).then_some(()));
  mouse(MOUSEEVENTF_LEFTUP);
  sleep(LOOK);
  let now = place(sign).unwrap();
  assert_eq!((now.left, now.top), (there.left, there.top), "it stays there");
  assert!(!program.data.path().join("shown.txt").exists(), "a drag opens no chat");
}

#[test]
#[ignore = "opens the Start menu"]
fn live_on_screen_sign_gives_way_to_the_start_menu() {
  let _turn = turn();
  let windows = Windows::new();
  let monitor = monitors()[0];
  let used = open_without_the_focus(&windows, on(&monitor, 300.0, 120.0, 600.0, 400.0), WHITE);
  let mut program = Program::ready_on_the_real_screen();
  program.begins(CLAUDE, "Claude Code");
  program.does(CLAUDE, uses(used));
  let sign = until("there is a sign", || program.signs().first().copied());
  let usual = place(sign).unwrap();
  let press = || {
    for does in [KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP] {
      sends(INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
          ki: KEYBDINPUT {
            wVk: VK_LWIN,
            dwFlags: does,
            ..Default::default()
          },
        },
      });
    }
  };
  press();
  let aside = until("it has gone to the right", || {
    place(sign).filter(|now| now.right == monitor.work.right - monitor.px(12.0))
  });
  sleep(LOOK);
  press();
  until("it is back", || place(sign).filter(|now| now.left == usual.left));
  assert_eq!(aside.bottom, usual.bottom);
}

#[test]
#[ignore = "shows windows on two monitors"]
fn live_on_screen_each_of_two_monitors_has_its_own() {
  let _turn = turn();
  let all = monitors();
  let [one, two, ..] = &all[..] else {
    panic!("this PC has one monitor, and the test needs two, best with two scales")
  };
  let windows = Windows::new();
  let [first, second] =
    [one, two].map(|monitor| open_without_the_focus(&windows, on(monitor, 300.0, 120.0, 600.0, 400.0), WHITE));
  let mut program = Program::ready_on_the_real_screen();
  program.begins(CLAUDE, "Claude Code");
  program.does(CLAUDE, uses(second));
  let around = |monitor: &Monitor, window: i64| place(window).unwrap().grown(monitor.px(4.0));
  program.awaits(around(two, second));
  sleep(LOOK);
  move_to(second, on(one, 500.0, 300.0, 600.0, 400.0));
  program.awaits(around(one, second));
  let sign = until("the sign has gone along", || {
    let mut signs = program.signs().into_iter().filter_map(place);
    signs.find(|sign| one.whole.holds(*sign))
  });
  assert_eq!(sign.height(), one.px(36.0));
  assert_eq!(
    (sign.left, sign.bottom),
    (one.work.left + one.px(12.0), one.work.bottom - one.px(12.0))
  );
  sleep(LOOK);

  move_to(second, on(two, 300.0, 120.0, 600.0, 400.0));
  program.does(CLAUDE, uses(first));
  for monitor in [one, two] {
    program.awaits(monitor.whole);
    let sign = until("each has a sign", || {
      let mut signs = program.signs().into_iter().filter_map(place);
      signs.find(|sign| monitor.whole.holds(*sign))
    });
    assert_eq!(
      (sign.left, sign.height()),
      (monitor.work.left + monitor.px(12.0), monitor.px(36.0))
    );
  }
  sleep(LOOK * 2);
}

#[test]
#[ignore = "shows a window that lies on two monitors"]
fn live_on_screen_tip_is_exact_beside_a_monitor_with_another_scale() {
  let _turn = turn();
  let all = monitors();
  let common_height = |left: &Monitor, right: &Monitor| {
    let (top, bottom) = (
      left.work.top.max(right.work.top),
      left.work.bottom.min(right.work.bottom),
    );
    let is_beside = left.whole.right == right.whole.left && left.scale != right.scale;
    (is_beside && bottom - top > 400).then_some((left.whole.right, top))
  };
  let mut pairs = all.iter().flat_map(|left| all.iter().map(move |right| (left, right)));
  let Some((edge, top)) = pairs.find_map(|(left, right)| common_height(left, right)) else {
    panic!("the test needs two monitors with two scales, one beside the other")
  };
  let windows = Windows::new();
  let used = open_without_the_focus(&windows, Area::at(edge - 400, top + 50, (800, 300)), DARK);
  let mut program = Program::ready_on_the_real_screen();
  program.begins(CLAUDE, "Claude Code");
  program.does(CLAUDE, uses(used));
  for x in [-70, -35, -25, -10, 10] {
    let to = Point {
      x: edge + x,
      y: top + 150,
    };
    program.does(CLAUDE, Act::Goes { window: used, to });
    let is_light = |by: i32| colour_at(to.x + by, to.y + by)[0] > 0x80;
    until("the light arrow is there", || is_light(6).then_some(()));
    sleep(LOOK);
    assert!(is_light(6) && !is_light(-3), "{} from the edge", to.x - edge);
  }
}

#[test]
#[ignore = "shows for ten seconds all that an agent can do, for somebody who looks at it"]
fn live_on_screen_everything_once_to_look_at() {
  let _turn = turn();
  let windows = Windows::new();
  let monitor = monitors()[0];
  let used = open_without_the_focus(&windows, on(&monitor, 300.0, 120.0, 900.0, 520.0), WHITE);
  let other = open_without_the_focus(&windows, on(&monitor, 900.0, 400.0, 500.0, 340.0), DARK);
  let mut program = Program::ready_on_the_real_screen();
  let at = |x: f32, y: f32| {
    let stands = place(used).unwrap();
    Point {
      x: stands.left + monitor.px(x),
      y: stands.top + monitor.px(y),
    }
  };
  let window = used;
  program.begins(CLAUDE, "Claude Code");
  program.does(
    CLAUDE,
    Act::Starts {
      app: "Parcel List".into(),
    },
  );
  sleep(LOOK);
  program.does(CLAUDE, uses(used));
  for (number, (x, y)) in (1..).zip([(100.0, 100.0), (500.0, 300.0), (200.0, 400.0)]) {
    program.does(CLAUDE, Act::Goes { window, to: at(x, y) });
    sleep(Duration::from_millis(350));
    let at = at(x, y);
    program.does(CLAUDE, Act::Presses { window, at, number });
    sleep(LOOK);
  }
  program.does(CLAUDE, Act::Types { window, at: None });
  sleep(LOOK);
  program.begins(CODEX, "Codex");
  program.does(CODEX, uses(other));
  program.does(CLAUDE, Act::HasTheMouse(true));
  let way = (0..=60).map(|step| {
    let turned = step as f32 / 60.0 * std::f32::consts::TAU;
    at(450.0 + 150.0 * turned.cos(), 260.0 + 150.0 * turned.sin())
  });
  let lasts = Duration::from_millis(1500);
  let way = way.collect();
  program.does(CLAUDE, Act::Drags { window, way, lasts });
  program.tell(&Order::WaitsForTheMouse {
    who: CODEX,
    has: "Claude Code".into(),
  });
  sleep(lasts + LOOK);
  program.does(CLAUDE, Act::WaitsForThePerson(true));
  sleep(LOOK);
  program.does(CLAUDE, Act::WaitsForThePerson(false));
  program.does(CLAUDE, Act::HasTheMouse(false));
  let what = Some(Asks::Yes);
  program.tell(&Order::Asks { who: CLAUDE, what });
  program.is_light();
  sleep(LOOK * 2);
  program.tell(&Order::Stopped { who: CLAUDE });
  program.tell(&Order::Ends { who: CODEX });
  until("nothing is left", || program.is_over().then_some(()));
}

const ASKS: &str = "SIMPLEHARNESS_ASKS_EXPLORER_FOR";

#[test]
#[ignore = "only `live_on_screen_a_chat_is_opened_outside_of_the_job` starts it"]
fn on_screen_asks_explorer_and_waits_for_its_end() {
  if let Ok(file) = env::var(ASKS) {
    by_explorer(file);
    sleep(Duration::from_secs(60));
  }
}

#[test]
#[ignore = "has Explorer start a small script, whose window is seen for a moment"]
fn live_on_screen_a_chat_is_opened_outside_of_the_job() {
  let folder = tempfile::tempdir().unwrap();
  let script = folder.path().join("goes-on.cmd");
  fs::write(
    &script,
    "@echo off\r\necho 1 > \"%~dp0began\"\r\nping -n 4 127.0.0.1 > nul\r\necho 1 > \"%~dp0ended\"\r\n",
  )
  .unwrap();
  let mut asks = Command::new(env::current_exe().unwrap())
    .args([
      "--exact",
      "on_screen::live::on_screen_asks_explorer_and_waits_for_its_end",
      "--ignored",
    ])
    .env(ASKS, &script)
    .spawn()
    .unwrap();
  // SAFETY: the job says how large what it is told is, and it is closed once.
  unsafe {
    let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let (about, size) = ((&raw const limits).cast(), size_of_val(&limits) as u32);
    SetInformationJobObject(job, JobObjectExtendedLimitInformation, about, size);
    AssignProcessToJobObject(job, asks.as_raw_handle());
    until("Explorer has started it", || {
      folder.path().join("began").exists().then_some(())
    });
    windows_sys::Win32::Foundation::CloseHandle(job);
  }
  until("the one that has asked is ended", || asks.try_wait().unwrap());
  assert!(!folder.path().join("ended").exists());
  until("the script goes on without it", || {
    folder.path().join("ended").exists().then_some(())
  });
}
