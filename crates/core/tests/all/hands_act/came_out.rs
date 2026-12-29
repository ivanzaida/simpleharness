use std::cell::Cell;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::thread;
use std::time::Duration;

use simpleharness_core::hands::act::Event;
use simpleharness_core::hands::{Aim, CameOut, Handle, Way};
use windows::Win32::UI::Controls::{EM_GETSEL, EM_REPLACESEL, EM_SETPASSWORDCHAR, EM_SETSEL};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_RETURN, VK_TAB};
use windows::Win32::UI::WindowsAndMessaging::WM_CHAR;
use windows::core::w;

use super::desk::MadeUpDesk;
use super::own::{self, FIELD, Own, ask, ask_with, element, middle, text, when_told};
use super::{MULTILINE, Room, child, done, write};

/// While one app does not answer, Windows lets this whole program wait for the answers of all others.
static STALLS: RwLock<()> = RwLock::new(());
const MAKES_LETTERS_LARGE: u32 = 0x88;

fn came_out(meant: &str, is: &str) -> CameOut {
  CameOut {
    meant: meant.into(),
    is: is.into(),
  }
}

fn fields(becomes: impl Fn(&str) -> String + 'static) -> (Own, Room) {
  let own = Own::new(vec![
    child("first", FIELD, MULTILINE, 0),
    child("second", FIELD, MULTILINE, 1),
  ]);
  let room = Room::new(own.handle);
  let first = own.child("first");
  focuses(&room, first, 1);
  room.desk.when_sent(move |desk, _| {
    let typed = just_typed(desk);
    if !typed.is_empty() {
      ask_with(first, EM_REPLACESEL, 1, &becomes(&typed));
    }
  });
  (own, room)
}

fn focuses(room: &Room, field: Handle, which: u32) {
  room.desk.focuses_control(field, which);
  room.world.focuses(Aim {
    which: Some(which),
    ..own::aim(field, Some(element(field)), middle(field))
  });
}

fn just_typed(desk: &MadeUpDesk) -> String {
  let typed = desk.sent().pop().unwrap().into_iter().filter_map(|event| match event {
    Event::Sign(sign) => Some(sign.to_string()),
    Event::Press(VK_RETURN) => Some("\r\n".into()),
    _ => None,
  });
  typed.collect()
}

fn told(room: &Room, text: &str) -> Vec<CameOut> {
  let mut hand = room.hand();
  assert_eq!(room.act_with(&mut *hand, write(text)).unwrap().way, Way::Real);
  let told = hand.came_out_differently();
  assert_eq!(hand.came_out_differently(), []);
  told
}

#[test]
fn hands_tell_a_text_that_came_out_differently_and_type_nothing_again() {
  let _together = STALLS.read().unwrap_or_else(PoisonError::into_inner);
  let (own, room) = fields(|sign| sign.replace('ö', "r"));
  ask_with(own.child("first"), EM_REPLACESEL, 0, "Before. ");
  assert_eq!(told(&room, "Größe\n12 😀"), [came_out("Größe\n12 😀", "Grrße\n12 😀")]);
  assert_eq!(text(own.child("first")), "Before. Grrße\r\n12 😀");
  assert_eq!(room.desk.sent().len(), 11);
}

#[test]
fn hands_say_nothing_of_a_text_that_is_there_as_it_was_meant() {
  let _together = STALLS.read().unwrap_or_else(PoisonError::into_inner);
  let (own, room) = fields(str::to_owned);
  ask_with(own.child("first"), EM_REPLACESEL, 0, "Before. ");
  assert_eq!(told(&room, "Größe\n12 😀"), []);
  assert_eq!(told(&room, "Go on"), []);
  assert_eq!(text(own.child("first")), "Before. Größe\r\n12 😀Go on");
}

#[test]
fn hands_tell_an_enter_that_is_missing_unless_it_has_replaced_what_was_selected() {
  let _together = STALLS.read().unwrap_or_else(PoisonError::into_inner);
  for ((from, to), all) in [((3, 3), vec![came_out("x\n", "x")]), ((3, 5), Vec::new())] {
    let own = Own::new(vec![child("lines", w!("EDIT"), MULTILINE, 0)]);
    let room = Room::new(own.handle);
    let lines = own.child("lines");
    ask_with(lines, EM_REPLACESEL, 0, "one\r\ntwo");
    ask(lines, EM_SETSEL, from, to);
    focuses(&room, lines, 1);
    room.world.watch(&room.window, move || text(lines));
    let is_missing = !all.is_empty();
    when_told(lines, move |message, sign| {
      if is_missing && (message, sign) == (WM_CHAR, usize::from(b'\r')) {
        // It takes the place of the one that is there, so there are no more than before.
        ask(lines, EM_SETSEL, 4, 6);
      }
    });
    let mut hand = room.hand();
    assert_eq!(room.act_with(&mut *hand, write("x\n")), done(Way::Message, true));
    assert_eq!(hand.came_out_differently(), all);
    assert_eq!(text(lines), "onex\r\ntwo");
  }
}

#[test]
fn hands_look_at_each_field_that_a_text_has_gone_to() {
  let _together = STALLS.read().unwrap_or_else(PoisonError::into_inner);
  let (own, room) = fields(str::to_owned);
  let [first, second] = ["first", "second"].map(|name| own.child(name));
  let [aims_first, aims_second] = [(first, 1), (second, 2)].map(|(field, which)| Aim {
    which: Some(which),
    ..own::aim(field, Some(element(field)), middle(field))
  });
  let world = room.world.clone();
  world.focuses(aims_first);
  room
    .desk
    .when_sent(move |desk, _| match &desk.sent().pop().unwrap()[..] {
      [Event::Press(VK_TAB), ..] => {
        desk.focuses_control(second, 2);
        world.focuses(aims_second.clone());
      }
      _ => {
        let typed = just_typed(desk);
        let count = desk.sent().len();
        let (field, typed) = if count < 4 {
          (first, typed)
        } else {
          (second, typed.to_uppercase())
        };
        ask_with(field, EM_REPLACESEL, 1, &typed);
      }
    });
  assert_eq!(told(&room, "abc\tde"), [came_out("de", "DE")]);
  assert_eq!([first, second].map(text), ["abc", "DE"]);
}

#[test]
fn hands_do_not_tell_what_the_person_has_typed_there_meanwhile() {
  let _together = STALLS.read().unwrap_or_else(PoisonError::into_inner);
  // After the last sign no other one looks for them any more.
  for when in [2, 4] {
    let (own, room) = fields(str::to_owned);
    let first = own.child("first");
    room.desk.when_sent(move |desk, count| {
      ask_with(first, EM_REPLACESEL, 1, &just_typed(desk));
      if count == when {
        desk.person_types();
        ask_with(first, EM_REPLACESEL, 1, " theirs ");
      }
    });
    assert_eq!(told(&room, "abcd"), []);
    assert_eq!(text(first).replace(" theirs ", ""), "abcd");
  }
}

#[test]
fn hands_tell_what_came_out_also_while_the_person_types_somewhere_else() {
  let _together = STALLS.read().unwrap_or_else(PoisonError::into_inner);
  for (is_there, all) in [(false, vec![came_out("New", "NEW")]), (true, Vec::new())] {
    let (_own, room) = takes_messages();
    let desk = room.desk.clone();
    let (mine, times) = (room.window.handle, Cell::new(0));
    // While it is waited for the text to stay as it is.
    room.world.watch(&room.window, move || {
      times.set(times.get() + 1);
      if times.get() == 3 {
        match is_there {
          true => drop(desk.person_clicks_and_nothing_comes(mine)),
          false => desk.person_types(),
        }
      }
      String::new()
    });
    let mut hand = room.hand();
    room.act_with(&mut *hand, write("New")).unwrap();
    assert_eq!(hand.came_out_differently(), all, "{is_there}");
  }
}

#[test]
fn hands_never_read_a_password_to_see_what_came_out() {
  let _together = STALLS.read().unwrap_or_else(PoisonError::into_inner);
  let (own, room) = fields(str::to_owned);
  let first = own.child("first");
  room.desk.when_sent(move |_, count| {
    ask_with(first, EM_REPLACESEL, 1, "x");
    if count == 3 {
      ask(first, EM_SETPASSWORDCHAR, usize::from(b'*'), 0);
    }
  });
  assert_eq!(told(&room, "abc"), []);
  assert_eq!(text(first), "xxx");
}

#[test]
fn hands_wait_with_it_until_an_app_that_is_behind_has_the_whole_text() {
  let _together = STALLS.read().unwrap_or_else(PoisonError::into_inner);
  let (own, room) = fields(str::to_owned);
  let first = own.child("first");
  let (tells, hears) = std::sync::mpsc::channel::<String>();
  let writes = thread::spawn(move || {
    while let Ok(typed) = hears.recv() {
      thread::sleep(Duration::from_millis(100));
      ask_with(first, EM_REPLACESEL, 1, &typed);
    }
  });
  room.desk.when_sent(move |desk, _| {
    let typed = just_typed(desk);
    if !typed.is_empty() {
      tells.send(typed).unwrap();
    }
  });
  assert_eq!(told(&room, "ten signs."), []);
  assert_eq!(text(first), "ten signs.");
  drop(room);
  writes.join().unwrap();
}

#[test]
fn hands_look_at_a_text_that_went_by_messages_too() {
  let _together = STALLS.read().unwrap_or_else(PoisonError::into_inner);
  let (own, room) = takes_messages();
  let line = own.child("line");
  room.world.watch(&room.window, move || text(line));
  let mut hand = room.hand();
  assert_eq!(room.act_with(&mut *hand, write("New")), done(Way::Message, true));
  assert_eq!(hand.came_out_differently(), [came_out("New", "NEW")]);
}

#[test]
fn hands_compare_a_text_also_if_an_app_does_not_say_in_time_what_is_selected() {
  let _alone = STALLS.write().unwrap_or_else(PoisonError::into_inner);
  let (own, room) = takes_messages();
  let line = own.child("line");
  room.world.watch(&room.window, move || text(line));
  let asked = Arc::new(AtomicU32::new(0));
  let asks = asked.clone();
  when_told(line, move |message, _| {
    if message == EM_GETSEL {
      asks.fetch_add(1, Ordering::Relaxed);
      thread::sleep(Duration::from_millis(1500));
    }
  });
  let mut hand = room.hand();
  assert_eq!(room.act_with(&mut *hand, write("New")), done(Way::Message, true));
  assert_eq!(hand.came_out_differently(), [came_out("New", "NEW")]);
  assert!(asked.load(Ordering::Relaxed) > 0, "the selection is had in another way");
}

fn takes_messages() -> (Own, Room) {
  let own = Own::new(vec![child("line", w!("EDIT"), MAKES_LETTERS_LARGE, 0)]);
  let room = Room::new(own.handle);
  let line = own.child("line");
  room.world.focuses(Aim {
    which: Some(1),
    ..own::aim(line, Some(element(line)), middle(line))
  });
  (own, room)
}
