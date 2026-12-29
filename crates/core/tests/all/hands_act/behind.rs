use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use simpleharness_core::hands::act::{ALT_GR, Event, Layout, SHIFT};
use simpleharness_core::hands::{Action, Aim, Button, Done, Trouble, Way, Why};
use windows::Win32::UI::Input::KeyboardAndMouse::{
  VIRTUAL_KEY, VK_A, VK_CONTROL, VK_E, VK_LCONTROL, VK_OEM_7, VK_RETURN, VK_RMENU, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::WM_APP;

use super::desk::MadeUpDesk;
use super::layout::{GERMAN_LAYOUT, MadeUpLayout};
use super::own::{self, Own, middle, post_with, when_told};
use super::{MINUTE, Room, THEIR_POINT, done, drag, key, takes_only_real_input, why, write};
use crate::support::windows::{button, password};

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
  let sent = [
    press(&[VK_SHIFT, VK_OEM_7]),
    lift(&[VK_OEM_7, VK_SHIFT]),
    press(&[VK_LCONTROL, VK_RMENU, VK_E]),
    lift(&[VK_E, VK_RMENU, VK_LCONTROL]),
  ];
  assert_eq!(behind.room.desk.sent(), sent);
}

fn press(keys: &[VIRTUAL_KEY]) -> Vec<Event> {
  keys.iter().copied().map(Event::Press).collect()
}

fn lift(keys: &[VIRTUAL_KEY]) -> Vec<Event> {
  keys.iter().copied().map(Event::Lift).collect()
}

#[test]
fn hands_hold_a_key_for_12_ms_and_wait_8_ms_before_the_next_one() {
  let behind = Behind::new(at_once);
  assert_eq!(behind.room.act(write("aÄ€\nb")), done(Way::Real, true));
  behind.has_read("aÄ€\nb");
  let (sent, sent_at) = (behind.room.desk.sent(), behind.room.desk.sent_at());
  assert_eq!(sent.len(), 10);
  for (at, pair) in sent_at.windows(2).enumerate() {
    let is_held = at % 2 == 0;
    assert_eq!(matches!(sent[at][0], Event::Press(_)), is_held, "{sent:?}");
    let least = Duration::from_millis(if is_held { 12 } else { 8 });
    assert!(pair[1] - pair[0] >= least, "{at}: {:?}", pair[1] - pair[0]);
  }
}

/// On a busy computer each look can come late, so it has to be quick only once.
fn lifts_at_once(happens: impl Fn(&Behind) -> Box<dyn Fn(&MadeUpDesk)>, ends: impl Fn(Result<Done, Trouble>)) {
  let mut quickest = MINUTE;
  for _ in 0..30 {
    let behind = Behind::new(at_once);
    let happens = happens(&behind);
    behind.also_when_sent(move |desk, count| {
      if count == 3 {
        happens(desk);
      }
    });
    ends(behind.room.act(write("aÄb")));
    let sent = [
      press(&[VK_A]),
      lift(&[VK_A]),
      press(&[VK_SHIFT, VK_OEM_7]),
      lift(&[VK_OEM_7, VK_SHIFT]),
    ];
    assert_eq!(behind.room.desk.sent(), sent);
    let at = behind.room.desk.sent_at();
    quickest = quickest.min(at[3] - at[2]);
    if quickest < Duration::from_millis(9) {
      return;
    }
  }
  panic!("it was held for {quickest:?} at least");
}

#[test]
fn hands_lift_the_keys_at_once_when_the_call_ends() {
  for how in [Why::Esc, Why::Gone, Why::Late] {
    lifts_at_once(
      |behind| {
        let stop = behind.room.call.stop.clone();
        Box::new(move |_| stop.now(how))
      },
      |went| assert_eq!(went, Err(Trouble::Stopped(how))),
    );
  }
}

#[test]
fn hands_lift_the_keys_at_once_when_the_person_clicks() {
  lifts_at_once(
    |behind| {
      let (world, window) = (behind.room.world.clone(), behind.room.window.clone());
      Box::new(move |desk| {
        desk.person_clicks(window.handle);
        world.removes(&window, "focus");
      })
    },
    |went| {
      let moved = why(went);
      assert!(moved.contains("2 of the 3 signs"), "{moved}");
    },
  );
}

#[test]
fn hands_lift_the_keys_also_when_nobody_sees_them_any_more() {
  let behind = Behind::new(at_once);
  let (stop, listening) = (behind.room.call.stop.clone(), behind.room.listening.clone());
  behind.also_when_sent(move |_, _| {
    *listening.is_unseen.borrow_mut() = Some(Box::new(|| true));
    stop.now(Why::Gone);
  });
  assert_eq!(behind.room.act(write("Äb")), Err(Trouble::Stopped(Why::Gone)));
  let sent = [press(&[VK_SHIFT, VK_OEM_7]), lift(&[VK_OEM_7, VK_SHIFT])];
  assert_eq!(behind.room.desk.sent(), sent);
}

#[test]
fn hands_lift_the_keys_of_which_windows_has_not_taken_all() {
  let (pressed, lifted) = (press(&[VK_SHIFT, VK_OEM_7]), lift(&[VK_OEM_7, VK_SHIFT]));
  let behind = Behind::new(at_once);
  behind.room.desk.does_not_take(|count, _| count == 1);
  assert!(why(behind.room.act(write("Äb"))).contains("did not take"));
  assert_eq!(behind.room.desk.sent(), [pressed.clone(), lifted.clone()]);

  let behind = Behind::new(at_once);
  behind.room.desk.does_not_take(|count, _| count == 2);
  assert_eq!(behind.room.act(write("Ä")), done(Way::Real, true));
  assert_eq!(behind.room.desk.sent(), [pressed, lifted.clone(), lifted]);

  let (own, room) = takes_only_real_input();
  let ctrl_click = Action::Click {
    target: room.at(own.child("draws")),
    button: Button::Left,
    times: 1,
    keys: "ctrl".into(),
  };
  room.desk.does_not_take(|count, _| count == 2);
  assert!(why(room.act(ctrl_click)).contains("did not take"));
  assert_eq!(
    room.desk.sent()[2],
    [
      Event::Move(middle(own.child("draws"))),
      Event::Up(Button::Left),
      Event::Lift(VK_CONTROL)
    ]
  );
}

#[test]
fn hands_do_nothing_more_while_windows_does_not_let_them_lift_a_key() {
  let behind = Behind::new(at_once);
  let (room, lifted) = (&behind.room, lift(&[VK_OEM_7, VK_SHIFT]));
  room.desk.does_not_take(|count, _| (2..=7).contains(&count));
  let mut hand = room.hand();
  assert!(why(room.act_with(&mut *hand, write("Äa"))).contains("did not take"));
  assert_eq!(room.desk.sent()[1..], [&lifted[..]; 3]);
  // A script can go on after an error, and the hand is still the same one.
  assert!(why(room.act_with(&mut *hand, write("a"))).contains("did not take"));
  assert_eq!(room.desk.sent()[4..], [&lifted[..]; 3]);

  assert_eq!(room.act_with(&mut *hand, write("a")), done(Way::Real, true));
  assert_eq!(room.desk.sent()[7..], [lifted, press(&[VK_A]), lift(&[VK_A])]);
  behind.has_read("Äa");
}

#[test]
fn hands_let_go_of_what_they_drag_only_where_they_have_taken_it() {
  for (goes_on, refusals) in [(true, 3), (false, 3), (false, 6)] {
    let (own, room) = takes_only_real_input();
    let (action, start, _) = drag(&own, &room);
    let lets_go = [Event::Move(start), Event::Up(Button::Left)];
    let left = Cell::new(refusals);
    room.desk.does_not_take(move |_, events| {
      let is_refused = events.contains(&Event::Up(Button::Left)) && left.get() > 0;
      left.set(left.get() - usize::from(is_refused));
      is_refused
    });
    let listening = room.listening.clone();
    room.desk.when_sent(move |_, count| {
      if count == 5 {
        *listening.is_unseen.borrow_mut() = Some(Box::new(|| true));
      }
    });
    let mut hand = room.hand();
    room.act_with(&mut *hand, action).unwrap_err();
    let tried = room.desk.sent().len();
    assert_eq!(room.desk.sent()[tried - 3..], [&lets_go[..]; 3]);
    assert_ne!(room.desk.is_at(), start, "it is still over another place");

    *room.listening.is_unseen.borrow_mut() = None;
    if goes_on {
      room.act_with(&mut *hand, key("ctrl+s")).unwrap();
    }
    drop(hand);
    let sent = room.desk.sent();
    match refusals {
      3 => assert_eq!(sent[tried], lets_go),
      // The button is still down, so the mouse is not led anywhere.
      _ => assert_eq!(sent[tried..], [&lets_go[..]; 3]),
    }
    let ups = sent.iter().flatten().filter(|event| matches!(event, Event::Up(_)));
    assert_eq!(ups.count(), if refusals == 3 { 4 } else { 6 });
  }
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
  behind.also_when_sent(move |_, count| layout.set(with_caps_lock(count % 14 < 8)));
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
      0..6 => Some(GERMAN_LAYOUT),
      6..10 => Some(MadeUpLayout {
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
    if count == 4 {
      desk.person_clicks(window.handle);
      world.removes(&window, "focus");
    }
  });
  let moved = why(room.act(write("abcd")));
  assert!(
    moved.contains("another place") && moved.contains("2 of the 4 signs"),
    "{moved}"
  );
  assert_eq!(room.desk.sent().len(), 4);
}

#[test]
fn hands_send_nothing_more_once_another_control_with_a_password_has_the_focus() {
  for (text, sent) in [("ab", 2), ("😀b", 1)] {
    let behind = Behind::new(at_once);
    let (desk, field) = (&behind.room.desk, behind.room.window.handle);
    desk.focuses_control(field, 1);
    behind.also_when_sent(move |desk, _| desk.focuses(field, true));
    let refused = why(behind.room.act(write(text)));
    assert!(
      refused.contains("password") && refused.contains("1 of the 2 signs"),
      "{refused}"
    );
    assert_eq!(desk.sent().len(), sent);
  }
}

#[test]
fn hands_look_before_each_key_where_windows_does_not_say_what_has_the_focus() {
  for (now, says) in [
    (Some(password("Code")), "password"),
    (None, "does not say which control"),
  ] {
    let behind = Behind::new(at_once);
    let (room, window) = (&behind.room, behind.room.window.handle);
    room.desk.does_not_say_what_has_the_focus_in(window);
    let aims = |control| Aim {
      control,
      ..own::aim(window, None, THEIR_POINT)
    };
    room.world.focuses(aims(Some(button("First digit"))));
    let (world, next) = (room.world.clone(), aims(now));
    behind.also_when_sent(move |_, _| world.focuses(next.clone()));
    let refused = why(room.act(write("12")));
    assert!(
      refused.contains(says) && refused.contains("1 of the 2 signs"),
      "{refused}"
    );
    assert_eq!(room.desk.sent().len(), 2);
  }
}

#[test]
fn hands_say_so_when_an_app_hangs_after_what_was_typed() {
  let behind = Behind::new(|_| Duration::from_secs(12));
  let hangs = Trouble::Hangs { app: "Notes".into() };
  assert_eq!(behind.room.act(write("ab")), Err(hangs));
}
