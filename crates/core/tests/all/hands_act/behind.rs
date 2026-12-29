use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use simpleharness_core::hands::act::{ALT_GR, Event, Layout, SHIFT};
use simpleharness_core::hands::{Trouble, Way, Why};
use windows::Win32::UI::Input::KeyboardAndMouse::{
  VIRTUAL_KEY, VK_E, VK_LCONTROL, VK_OEM_7, VK_RETURN, VK_RMENU, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::WM_APP;

use super::desk::MadeUpDesk;
use super::layout::{GERMAN_LAYOUT, MadeUpLayout};
use super::own::{Own, post_with, when_told};
use super::{MINUTE, Room, done, takes_only_real_input, why, write};

const COMES_TO_A_KEY: u32 = WM_APP + 40;
const IS_PRESSED: usize = 1 << 16;
const CAPS_LOCK: usize = 1 << 17;
const HAS_GERMAN_SIGNS: usize = 1 << 18;

type Also = Box<dyn Fn(&MadeUpDesk, usize)>;

/// It gets keys as an app does from Windows. The message of a key says which one it is, and what is held is known by the
/// messages before it. One of a sign without a key says only that there is one, and which it is the app asks when it comes
/// to it: by then that is the last one that was sent.
struct Behind {
  _own: Own,
  room: Room,
  read: Arc<Mutex<Vec<u16>>>,
  also: Rc<RefCell<Option<Also>>>,
  layout: Rc<Cell<Option<MadeUpLayout>>>,
}

impl Behind {
  fn new(takes: impl Fn(usize) -> Duration + Send + Sync + 'static) -> Self {
    let (own, room) = takes_only_real_input();
    let layout = Rc::new(Cell::new(Some(GERMAN_LAYOUT)));
    let now = layout.clone();
    room
      .desk
      .has_layout(move || now.get().map(|layout| Box::new(layout) as _));
    let (field, read) = (own.child("draws"), Arc::new(Mutex::new(Vec::new())));
    let last_sent = Arc::new(AtomicU16::new(0));
    let (reads, last, held) = (read.clone(), last_sent.clone(), Mutex::new(HashSet::new()));
    when_told(field, move |message, what| {
      if message != COMES_TO_A_KEY {
        return;
      }
      let (key, is_pressed) = (VIRTUAL_KEY(what as u16), what & IS_PRESSED != 0);
      if [VK_SHIFT, VK_LCONTROL, VK_RMENU].contains(&key) {
        let mut held = held.lock().unwrap();
        match is_pressed {
          true => held.insert(key.0),
          false => held.remove(&key.0),
        };
        return;
      }
      if !is_pressed {
        return;
      }
      let count = reads.lock().unwrap().len();
      thread::sleep(takes(count));
      let has = |key: VIRTUAL_KEY| held.lock().unwrap().contains(&key.0);
      let holds = if has(VK_SHIFT) { SHIFT } else { 0 } | if has(VK_LCONTROL) && has(VK_RMENU) { ALT_GR } else { 0 };
      let layout = MadeUpLayout {
        has_german_signs: what & HAS_GERMAN_SIGNS != 0,
        is_caps_lock_on: what & CAPS_LOCK != 0,
      };
      let sign = match key {
        VIRTUAL_KEY(0) => return reads.lock().unwrap().push(last.load(Ordering::SeqCst)),
        VK_RETURN => '\n',
        key => layout.typed_by(key, holds).unwrap_or('?'),
      };
      reads.lock().unwrap().extend(sign.encode_utf16(&mut [0; 2]).iter());
    });
    let also: Rc<RefCell<Option<Also>>> = Rc::default();
    let (happens, now) = (also.clone(), layout.clone());
    room.desk.when_sent(move |desk, count| {
      let how = now.get().map_or(0, |layout| {
        let caps_lock = if layout.is_caps_lock_on { CAPS_LOCK } else { 0 };
        caps_lock | if layout.has_german_signs { HAS_GERMAN_SIGNS } else { 0 }
      });
      for event in desk.sent().pop().unwrap() {
        match event {
          Event::Sign(sign) => {
            for unit in sign.encode_utf16(&mut [0; 2]) {
              last_sent.store(*unit, Ordering::SeqCst);
              post_with(field, COMES_TO_A_KEY, IS_PRESSED);
            }
          }
          Event::Press(key) => post_with(field, COMES_TO_A_KEY, usize::from(key.0) | IS_PRESSED | how),
          Event::Lift(key) => post_with(field, COMES_TO_A_KEY, key.0.into()),
          _ => {}
        }
      }
      if let Some(also) = &*happens.borrow() {
        also(desk, count);
      }
    });
    Self {
      _own: own,
      room,
      read,
      also,
      layout,
    }
  }

  fn also_when_sent(&self, happens: impl Fn(&MadeUpDesk, usize) + 'static) {
    *self.also.borrow_mut() = Some(Box::new(happens));
  }

  #[track_caller]
  fn has_read(&self, text: &str) {
    let ends = Instant::now() + MINUTE;
    let read = || String::from_utf16_lossy(&self.read.lock().unwrap());
    while read().chars().count() < text.chars().count() && Instant::now() < ends {
      thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(read(), text);
  }

  fn signs_without_a_key(&self) -> String {
    self.room.desk.typed()
  }
}

fn at_once(_: usize) -> Duration {
  Duration::ZERO
}

#[test]
fn hands_write_exactly_into_an_app_that_is_behind() {
  let behind = Behind::new(|count| {
    Duration::from_millis(match count {
      0..3 => 400,
      _ if count % 40 == 0 => 120,
      _ => 0,
    })
  });
  let line = "Fähre nach Föhr: 12,50 € (je Weg) & \"Größe\" {[ÄÖÜ äöü ß]} an a.b_c@example.org, 100% ~ §3 \\ 20°!";
  let text = [line; 3].join("\n");
  assert_eq!(behind.room.act(write(&text)), done(Way::Real, true));
  behind.has_read(&text);
  assert_eq!(behind.signs_without_a_key(), "");
}

#[test]
fn hands_hold_shift_and_alt_gr_only_for_the_sign_that_needs_them() {
  let behind = Behind::new(at_once);
  assert_eq!(behind.room.act(write("Ä€")), done(Way::Real, true));
  let shifted = [
    Event::Press(VK_SHIFT),
    Event::Press(VK_OEM_7),
    Event::Lift(VK_OEM_7),
    Event::Lift(VK_SHIFT),
  ];
  let with_alt_gr = [
    Event::Press(VK_LCONTROL),
    Event::Press(VK_RMENU),
    Event::Press(VK_E),
    Event::Lift(VK_E),
    Event::Lift(VK_RMENU),
    Event::Lift(VK_LCONTROL),
  ];
  assert_eq!(behind.room.desk.sent(), [shifted.to_vec(), with_alt_gr.to_vec()]);
}

#[test]
fn hands_write_the_same_whatever_becomes_of_caps_lock_meanwhile() {
  let behind = Behind::new(at_once);
  let with_caps_lock = |is_caps_lock_on| {
    Some(MadeUpLayout {
      is_caps_lock_on,
      ..GERMAN_LAYOUT
    })
  };
  behind.layout.set(with_caps_lock(true));
  let layout = behind.layout.clone();
  behind.also_when_sent(move |_, count| layout.set(with_caps_lock(count % 7 < 4)));
  let text = "Größe ÄÖÜ äöü 1! ß? a@b.de 5 € AbCdEfGhIj";
  assert_eq!(behind.room.act(write(text)), done(Way::Real, true));
  behind.has_read(text);
  assert_eq!(behind.signs_without_a_key(), "");
}

#[test]
fn hands_write_what_no_key_types_as_a_sign_of_its_own() {
  let behind = Behind::new(at_once);
  // The first waits for the next one, and the layout has none of the others.
  assert_eq!(behind.room.act(write("a^b – Привет!")), done(Way::Real, true));
  behind.has_read("a^b – Привет!");
  assert_eq!(behind.signs_without_a_key(), "^–Привет");
  assert_eq!(behind.room.act(write("😀")), done(Way::Real, true));
  assert_eq!(behind.room.desk.sent().last(), Some(&vec![Event::Sign('😀')]));

  // Something takes the keys there, to make other signs of them.
  let behind = Behind::new(at_once);
  behind.layout.set(None);
  assert_eq!(behind.room.act(write("ni hao")), done(Way::Real, true));
  behind.has_read("ni hao");
  assert_eq!(behind.signs_without_a_key(), "ni hao");
}

#[test]
fn hands_go_by_the_layout_that_is_there_when_they_come_to_a_sign() {
  let behind = Behind::new(at_once);
  let layout = behind.layout.clone();
  behind.also_when_sent(move |_, count| {
    layout.set(match count {
      0..3 => Some(GERMAN_LAYOUT),
      3..6 => Some(MadeUpLayout {
        has_german_signs: false,
        ..GERMAN_LAYOUT
      }),
      _ => None,
    });
  });
  assert_eq!(behind.room.act(write("äöüaöüaö")), done(Way::Real, true));
  behind.has_read("äöüaöüaö");
  assert_eq!(behind.signs_without_a_key(), "öüaö");
}

#[test]
fn hands_stop_while_an_app_is_behind() {
  let behind = Behind::new(|_| Duration::from_millis(300));
  let stop = behind.room.call.stop.clone();
  behind.also_when_sent(move |_, count| {
    if count == 2 {
      stop.now(Why::Esc);
    }
  });
  let began = Instant::now();
  assert_eq!(behind.room.act(write("abcd")), Err(Trouble::Stopped(Why::Esc)));
  assert!(began.elapsed() < Duration::from_secs(5), "{:?}", began.elapsed());
  assert_eq!(behind.room.desk.sent().len(), 2);
}

#[test]
fn hands_leave_the_person_who_clicks_while_an_app_is_behind() {
  let behind = Behind::new(|_| Duration::from_millis(300));
  let (room, world, window) = (&behind.room, behind.room.world.clone(), behind.room.window.clone());
  behind.also_when_sent(move |desk, count| {
    if count == 2 {
      desk.person_clicks(window.handle);
      world.removes(&window, "focus");
    }
  });
  let moved = why(room.act(write("abcd")));
  assert!(
    moved.contains("another place") && moved.contains("2 of the 4 signs"),
    "{moved}"
  );
  assert_eq!(room.desk.sent().len(), 2);
}

#[test]
fn hands_send_nothing_more_once_another_control_with_a_password_has_the_focus() {
  for text in ["ab", "😀b"] {
    let behind = Behind::new(at_once);
    let (desk, field) = (&behind.room.desk, behind.room.window.handle);
    desk.focuses_control(field, 1);
    behind.also_when_sent(move |desk, _| desk.focuses(field, true));
    let refused = why(behind.room.act(write(text)));
    assert!(
      refused.contains("password") && refused.contains("1 of the 2 signs"),
      "{refused}"
    );
    assert_eq!(desk.sent().len(), 1);
  }
}

#[test]
fn hands_say_so_when_an_app_hangs_after_what_was_typed() {
  let behind = Behind::new(|_| Duration::from_secs(12));
  let hangs = Trouble::Hangs { app: "Notes".into() };
  assert_eq!(behind.room.act(write("ab")), Err(hangs));
}
