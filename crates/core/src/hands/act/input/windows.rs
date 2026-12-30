use std::time::Duration;

use windows::Win32::UI::Input::KeyboardAndMouse::{
  GetDoubleClickTime, GetKeyboardLayout, HKL, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS,
  KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC, MOUSE_EVENT_FLAGS,
  MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
  MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK,
  MOUSEEVENTF_WHEEL, MOUSEINPUT, MapVirtualKeyExW, SendInput, VIRTUAL_KEY, VK_DELETE, VK_DOWN, VK_END, VK_HOME,
  VK_INSERT, VK_LBUTTON, VK_LEFT, VK_MBUTTON, VK_NEXT, VK_PRIOR, VK_RBUTTON, VK_RIGHT, VK_RMENU, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
  GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_SWAPBUTTON, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
  WHEEL_DELTA,
};

use crate::hands::act::desk::Event;
use crate::hands::act::person::OURS;
use crate::hands::{Area, Button, Point, Trouble, window};

/// Without this mark they are the keys of the number pad, which are digits while shift is held, and AltGr is the left Alt.
const EXTENDED: [VIRTUAL_KEY; 11] = [
  VK_INSERT, VK_DELETE, VK_HOME, VK_END, VK_PRIOR, VK_NEXT, VK_UP, VK_DOWN, VK_LEFT, VK_RIGHT, VK_RMENU,
];

pub fn is_extended(key: VIRTUAL_KEY) -> bool {
  EXTENDED.contains(&key)
}

pub fn send(events: &[Event]) -> Result<(), Trouble> {
  let focus = window::keyboard_in(0).and_then(|keyboard| keyboard.focus);
  // SAFETY: it only asks for the layout of a thread.
  let layout = unsafe { GetKeyboardLayout(focus.map_or(0, window::thread_of)) };
  let inputs = events.iter().flat_map(|event| inputs(*event, screens(), layout));
  let inputs: Vec<INPUT> = inputs.collect();
  match go(&inputs) == inputs.len() {
    true => Ok(()),
    false => Err(Trouble::Refused(
      "Windows did not take the mouse and keyboard from us just now.".into(),
    )),
  }
}

pub fn double_click_time() -> Duration {
  // SAFETY: it only asks for a setting.
  Duration::from_millis(unsafe { GetDoubleClickTime() }.into())
}

pub fn nudge() {
  go(&[mouse(MOUSE_EVENT_FLAGS(0), Point::default(), 0)]);
}

/// As Windows knows it, once it has looked which button the person has made the first.
pub fn key_of(button: Button) -> VIRTUAL_KEY {
  match physical(button) {
    Button::Left => VK_LBUTTON,
    Button::Right => VK_RBUTTON,
    Button::Middle => VK_MBUTTON,
  }
}

fn go(inputs: &[INPUT]) -> usize {
  // SAFETY: it is told how large one of them is.
  unsafe { SendInput(inputs, size_of::<INPUT>() as i32) as usize }
}

fn screens() -> Area {
  // SAFETY: it only asks for numbers.
  let [x, y, width, height] = [
    SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN,
    SM_CXVIRTUALSCREEN,
    SM_CYVIRTUALSCREEN,
  ]
  .map(|what| unsafe { GetSystemMetrics(what) });
  Area { x, y, width, height }
}

fn physical(button: Button) -> Button {
  // SAFETY: it only asks for a setting.
  let is_swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
  match button {
    Button::Left if is_swapped => Button::Right,
    Button::Right if is_swapped => Button::Left,
    button => button,
  }
}

fn inputs(event: Event, screens: Area, layout: HKL) -> Vec<INPUT> {
  let button = |button, [left, right, middle]: [MOUSE_EVENT_FLAGS; 3]| {
    let flags = match physical(button) {
      Button::Left => left,
      Button::Right => right,
      Button::Middle => middle,
    };
    vec![mouse(flags, Point::default(), 0)]
  };
  match event {
    Event::Move(to) => {
      let flags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
      vec![mouse(flags, share_of(screens, to), 0)]
    }
    Event::Down(which) => button(
      which,
      [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_MIDDLEDOWN],
    ),
    Event::Up(which) => button(which, [MOUSEEVENTF_LEFTUP, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_MIDDLEUP]),
    Event::Press(which) => vec![key(which, KEYBD_EVENT_FLAGS(0), layout)],
    Event::Lift(which) => vec![key(which, KEYEVENTF_KEYUP, layout)],
    Event::Sign(sign) => sign
      .encode_utf16(&mut [0; 2])
      .iter()
      .flat_map(|unit| [unicode(*unit, KEYBD_EVENT_FLAGS(0)), unicode(*unit, KEYEVENTF_KEYUP)])
      .collect(),
    Event::Wheel { down, right } => {
      let notch = WHEEL_DELTA as i32;
      let turned = [(MOUSEEVENTF_WHEEL, -down), (MOUSEEVENTF_HWHEEL, right)];
      let turned = turned.into_iter().filter(|(_, notches)| *notches != 0);
      turned
        .map(|(flags, notches)| mouse(flags, Point::default(), notches * notch))
        .collect()
    }
  }
}

/// In shares of 65536 of all screens. It aims at the middle of a pixel, for the share is rounded down to one.
fn share_of(screens: Area, point: Point) -> Point {
  let share = |at: i32, from: i32, size: i32| {
    let size = i64::from(size.max(1));
    ((i64::from(at - from) * 65536 + 32768) / size) as i32
  };
  Point {
    x: share(point.x, screens.x, screens.width),
    y: share(point.y, screens.y, screens.height),
  }
}

fn mouse(flags: MOUSE_EVENT_FLAGS, at: Point, wheel: i32) -> INPUT {
  let mi = MOUSEINPUT {
    dx: at.x,
    dy: at.y,
    mouseData: wheel as u32,
    dwFlags: flags,
    time: 0,
    dwExtraInfo: OURS,
  };
  INPUT {
    r#type: INPUT_MOUSE,
    Anonymous: INPUT_0 { mi },
  }
}

fn key(key: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS, layout: HKL) -> INPUT {
  // SAFETY: it only reads a table.
  let scan = unsafe { MapVirtualKeyExW(key.0.into(), MAPVK_VK_TO_VSC, Some(layout)) } as u16;
  let flags = match is_extended(key) {
    true => flags | KEYEVENTF_EXTENDEDKEY,
    false => flags,
  };
  keyboard(key, scan, flags)
}

fn unicode(unit: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
  keyboard(VIRTUAL_KEY(0), unit, flags | KEYEVENTF_UNICODE)
}

fn keyboard(key: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
  let ki = KEYBDINPUT {
    wVk: key,
    wScan: scan,
    dwFlags: flags,
    time: 0,
    dwExtraInfo: OURS,
  };
  INPUT {
    r#type: INPUT_KEYBOARD,
    Anonymous: INPUT_0 { ki },
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn hands_move_the_pointer_to_the_very_pixel() {
    for screens in [
      Area {
        x: 0,
        y: 0,
        width: 2880,
        height: 1620,
      },
      Area {
        x: -1920,
        y: -300,
        width: 5760,
        height: 2459,
      },
    ] {
      for at in 0..screens.width {
        let point = Point {
          x: screens.x + at,
          y: screens.y + at % screens.height,
        };
        let share = share_of(screens, point);
        // Windows rounds down as well.
        let back = |share: i32, size: i32| ((i64::from(share) * i64::from(size)) >> 16) as i32;
        assert_eq!(back(share.x, screens.width) + screens.x, point.x);
        assert_eq!(back(share.y, screens.height) + screens.y, point.y);
      }
    }
  }

  #[test]
  fn hands_mark_all_that_they_send_and_lift_all_that_they_press() {
    let events = [
      Event::Press(VK_LEFT),
      Event::Sign('😀'),
      Event::Lift(VK_LEFT),
      Event::Wheel { down: 2, right: 0 },
    ];
    let sent: Vec<_> = events
      .into_iter()
      .flat_map(|event| inputs(event, screens(), HKL::default()))
      .collect();
    assert_eq!(sent.len(), 7);
    let (mouse, keys): (Vec<_>, Vec<_>) = sent.into_iter().partition(|input| input.r#type == INPUT_MOUSE);
    // SAFETY: what they are was looked at above.
    let (wheel, keys): (_, Vec<_>) =
      unsafe { (mouse[0].Anonymous.mi, keys.iter().map(|key| key.Anonymous.ki).collect()) };
    assert_eq!((wheel.mouseData as i32, wheel.dwExtraInfo), (-240, OURS));
    assert!(keys.iter().all(|key| key.dwExtraInfo == OURS));
    assert!(keys[0].dwFlags.contains(KEYEVENTF_EXTENDEDKEY));
    let lifted = keys.iter().filter(|key| key.dwFlags.contains(KEYEVENTF_KEYUP));
    assert_eq!((keys.len(), lifted.count()), (6, 3));
  }
}
