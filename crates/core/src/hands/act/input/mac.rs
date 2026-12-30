use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use objc2_app_kit::NSEvent;
use objc2_core_foundation::{CFRetained, CGPoint};
use objc2_core_graphics::{
  CGEvent, CGEventField, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation, CGEventType,
  CGMouseButton, CGScrollEventUnit,
};

use crate::hands::act::desk::Event;
use crate::hands::act::keys::{ALT, CMD, CTRL, Key, SHIFT_KEY};
use crate::hands::act::person::OURS;
use crate::hands::{Button, Point, Trouble};

const LINES_OF_A_NOTCH: i32 = 3;
const BUTTONS: u16 = 0x1000;
const PAD: CGEventFlags = CGEventFlags(CGEventFlags::MaskNumericPad.0 | CGEventFlags::MaskSecondaryFn.0);
/// As a real keyboard has it, and some apps go by it.
const WITH_FN: [u16; 26] = [
  114, 115, 116, 117, 119, 121, 122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111, 105, 107, 113, 106, 64, 79, 80,
  90,
];

/// What we hold down between one call and the next.
#[derive(Clone, Copy)]
struct Holds {
  flags: CGEventFlags,
  button: Option<Button>,
}

static HOLDS: Mutex<Holds> = Mutex::new(Holds {
  flags: CGEventFlags(0),
  button: None,
});

struct Sender {
  source: Option<CFRetained<CGEventSource>>,
  holds: Holds,
  at: CGPoint,
  clicks: i64,
  pressed: Option<Button>,
}

pub fn send(events: &[Event]) -> Result<(), Trouble> {
  let mut holds = HOLDS.lock().unwrap_or_else(PoisonError::into_inner);
  let here = CGEvent::new(None).map(|here| CGEvent::location(Some(&here)));
  let mut sender = Sender {
    source: CGEventSource::new(CGEventSourceStateID::Private),
    holds: *holds,
    at: here.unwrap_or(CGPoint::ZERO),
    clicks: 0,
    pressed: None,
  };
  // Else the person's own mouse stands still for a moment after it.
  CGEventSource::set_local_events_suppression_interval(sender.source.as_deref(), 0.0);
  let all: Option<Vec<_>> = events.iter().map(|event| sender.made_of(*event)).collect();
  let Some(all) = all else {
    return Err(Trouble::Refused(
      "macOS did not take the mouse and keyboard from us just now.".into(),
    ));
  };
  for event in all.iter().flatten() {
    CGEvent::post(CGEventTapLocation::SessionEventTap, Some(event));
  }
  *holds = sender.holds;
  Ok(())
}

pub fn double_click_time() -> Duration {
  Duration::from_secs_f64(NSEvent::doubleClickInterval())
}

/// No key has such a number, so that a button can be told from all of them.
pub fn key_of(button: Button) -> Key {
  Key(BUTTONS + number_of(button).0 as u16)
}

pub fn button_of(key: Key) -> Option<CGMouseButton> {
  key.0.checked_sub(BUTTONS).map(|number| CGMouseButton(number.into()))
}

fn number_of(button: Button) -> CGMouseButton {
  match button {
    Button::Left => CGMouseButton::Left,
    Button::Right => CGMouseButton::Right,
    Button::Middle => CGMouseButton::Center,
  }
}

fn flag_of(key: Key) -> Option<CGEventFlags> {
  Some(match key {
    SHIFT_KEY => CGEventFlags::MaskShift,
    CTRL => CGEventFlags::MaskControl,
    ALT => CGEventFlags::MaskAlternate,
    CMD => CGEventFlags::MaskCommand,
    _ => return None,
  })
}

impl Sender {
  /// `None` if macOS does not make one of them, and then none is sent.
  fn made_of(&mut self, event: Event) -> Option<Vec<CFRetained<CGEvent>>> {
    let made = match event {
      Event::Move(to) => {
        // The middle of what the point stands for.
        self.at = middle_of(to);
        self.pressed = None;
        let kind = match self.holds.button {
          None => CGEventType::MouseMoved,
          Some(Button::Left) => CGEventType::LeftMouseDragged,
          Some(Button::Right) => CGEventType::RightMouseDragged,
          Some(Button::Middle) => CGEventType::OtherMouseDragged,
        };
        vec![self.mouse(kind, self.holds.button.unwrap_or(Button::Left))?]
      }
      Event::Down(button) => {
        self.clicks = if self.pressed == Some(button) {
          self.clicks + 1
        } else {
          1
        };
        (self.pressed, self.holds.button) = (Some(button), Some(button));
        let kind = match button {
          Button::Left => CGEventType::LeftMouseDown,
          Button::Right => CGEventType::RightMouseDown,
          Button::Middle => CGEventType::OtherMouseDown,
        };
        vec![self.mouse(kind, button)?]
      }
      Event::Up(button) => {
        self.holds.button = None;
        let kind = match button {
          Button::Left => CGEventType::LeftMouseUp,
          Button::Right => CGEventType::RightMouseUp,
          Button::Middle => CGEventType::OtherMouseUp,
        };
        vec![self.mouse(kind, button)?]
      }
      Event::Press(key) => {
        if let Some(flag) = flag_of(key) {
          self.holds.flags |= flag;
        }
        vec![self.key(key, true)?]
      }
      Event::Lift(key) => {
        if let Some(flag) = flag_of(key) {
          self.holds.flags &= !flag;
        }
        vec![self.key(key, false)?]
      }
      Event::Sign(sign) => vec![self.sign(sign, true)?, self.sign(sign, false)?],
      Event::Wheel { down, right } => vec![self.wheel(down, right)?],
    };
    Some(made)
  }

  fn finished(&self, event: CFRetained<CGEvent>, flags: CGEventFlags) -> CFRetained<CGEvent> {
    CGEvent::set_flags(Some(&event), flags);
    CGEvent::set_integer_value_field(Some(&event), CGEventField::EventSourceUserData, OURS as i64);
    event
  }

  fn mouse(&self, kind: CGEventType, button: Button) -> Option<CFRetained<CGEvent>> {
    let event = CGEvent::new_mouse_event(self.source.as_deref(), kind, self.at, number_of(button))?;
    if kind != CGEventType::MouseMoved {
      CGEvent::set_integer_value_field(Some(&event), CGEventField::MouseEventClickState, self.clicks.max(1));
    }
    Some(self.finished(event, self.holds.flags))
  }

  fn key(&self, key: Key, is_down: bool) -> Option<CFRetained<CGEvent>> {
    let event = CGEvent::new_keyboard_event(self.source.as_deref(), key.0, is_down)?;
    let more = match key.0 {
      123..=126 => PAD,
      code if WITH_FN.contains(&code) => CGEventFlags::MaskSecondaryFn,
      _ => CGEventFlags(0),
    };
    Some(self.finished(event, self.holds.flags | more))
  }

  fn sign(&self, sign: char, is_down: bool) -> Option<CFRetained<CGEvent>> {
    let event = CGEvent::new_keyboard_event(self.source.as_deref(), 0, is_down)?;
    let mut units = [0; 2];
    let units = sign.encode_utf16(&mut units);
    // SAFETY: it reads as many of them as there are.
    unsafe { CGEvent::keyboard_set_unicode_string(Some(&event), units.len() as _, units.as_ptr()) };
    Some(self.finished(event, CGEventFlags(0)))
  }

  fn wheel(&self, down: i32, right: i32) -> Option<CFRetained<CGEvent>> {
    let [down, right] = [down, right].map(|notches| -notches * LINES_OF_A_NOTCH);
    let source = self.source.as_deref();
    let event = CGEvent::new_scroll_wheel_event2(source, CGScrollEventUnit::Line, 2, down, right, 0)?;
    CGEvent::set_location(Some(&event), self.at);
    Some(self.finished(event, self.holds.flags))
  }
}

fn middle_of(point: Point) -> CGPoint {
  CGPoint::new(f64::from(point.x) + 0.5, f64::from(point.y) + 0.5)
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::hands::act::keys::ENTER;

  fn made(events: &[Event]) -> Vec<CFRetained<CGEvent>> {
    let mut sender = Sender {
      source: CGEventSource::new(CGEventSourceStateID::Private),
      holds: Holds {
        flags: CGEventFlags(0),
        button: None,
      },
      at: CGPoint::ZERO,
      clicks: 0,
      pressed: None,
    };
    events
      .iter()
      .flat_map(|event| sender.made_of(*event).unwrap())
      .collect()
  }

  fn number(event: &CGEvent, field: CGEventField) -> i64 {
    CGEvent::integer_value_field(Some(event), field)
  }

  #[test]
  fn hands_mark_all_that_they_send() {
    let (left, at) = (Button::Left, Point { x: 40, y: 30 });
    let events = [
      Event::Move(at),
      Event::Down(left),
      Event::Up(left),
      Event::Press(ENTER),
      Event::Lift(ENTER),
      Event::Sign('😀'),
      Event::Wheel { down: 2, right: 0 },
    ];
    let sent = made(&events);
    assert_eq!(sent.len(), 8);
    let ours = |event: &CFRetained<CGEvent>| number(event, CGEventField::EventSourceUserData) == OURS as i64;
    assert!(sent.iter().all(ours));
    assert_eq!(CGEvent::location(Some(&sent[1])), CGPoint::new(40.5, 30.5));
    assert_eq!(number(&sent[7], CGEventField::ScrollWheelEventDeltaAxis1), -6);
  }

  #[test]
  fn hands_tell_an_app_of_two_clicks_and_of_a_drag() {
    let (left, at) = (Button::Left, Point { x: 1, y: 1 });
    let clicks = made(&[
      Event::Move(at),
      Event::Down(left),
      Event::Up(left),
      Event::Down(left),
      Event::Up(left),
    ]);
    let clicks = clicks[1..]
      .iter()
      .map(|event| number(event, CGEventField::MouseEventClickState));
    assert_eq!(clicks.collect::<Vec<_>>(), [1, 1, 2, 2]);
    let dragged = made(&[Event::Down(left), Event::Move(at), Event::Up(left), Event::Move(at)]);
    let kinds = dragged.iter().map(|event| CGEvent::r#type(Some(event)));
    let of_a_drag = [
      CGEventType::LeftMouseDown,
      CGEventType::LeftMouseDragged,
      CGEventType::LeftMouseUp,
      CGEventType::MouseMoved,
    ];
    assert_eq!(kinds.collect::<Vec<_>>(), of_a_drag);
  }

  #[test]
  fn hands_hold_a_key_for_all_that_comes_until_it_is_lifted() {
    let sent = made(&[
      Event::Press(CMD),
      Event::Press(Key(0)),
      Event::Lift(Key(0)),
      Event::Lift(CMD),
      Event::Press(Key(124)),
    ]);
    let flags: Vec<_> = sent.iter().map(|event| CGEvent::flags(Some(event))).collect();
    let is_held = |flags: &CGEventFlags| flags.contains(CGEventFlags::MaskCommand);
    assert_eq!(
      flags.iter().map(is_held).collect::<Vec<_>>(),
      [true, true, true, false, false]
    );
    assert!(flags[4].contains(PAD));
  }
}
