use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use simpleharness_core::hands::act::Event;
use simpleharness_core::hands::{Trouble, Way, Why};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_RETURN;
use windows::Win32::UI::WindowsAndMessaging::WM_APP;

use super::desk::MadeUpDesk;
use super::own::{Own, post_with, when_told};
use super::{Room, done, takes_only_real_input, why, write};

const COMES_TO_A_KEY: u32 = WM_APP + 40;
const BLOCKED: Duration = Duration::from_secs(4);

type Also = Box<dyn Fn(&MadeUpDesk, usize)>;

/// It gets keys as an app does from Windows: each message says only that there is a sign, and which one it is the app asks
/// when it comes to it. By then that is the last one that was sent.
struct Behind {
  _own: Own,
  room: Room,
  read: Arc<Mutex<Vec<u16>>>,
  also: Rc<RefCell<Option<Also>>>,
}

impl Behind {
  fn new(takes: impl Fn(usize) -> Duration + Send + Sync + 'static) -> Self {
    let (own, room) = takes_only_real_input();
    let (field, read) = (own.child("draws"), Arc::new(Mutex::new(Vec::new())));
    let last_sent = Arc::new(AtomicU16::new(0));
    let (reads, last) = (read.clone(), last_sent.clone());
    when_told(field, move |message, key| {
      if message == COMES_TO_A_KEY {
        let count = reads.lock().unwrap().len();
        thread::sleep(takes(count));
        let unit = match key {
          0 => last.load(Ordering::SeqCst),
          _ => u16::from(b'\n'),
        };
        reads.lock().unwrap().push(unit);
      }
    });
    let also: Rc<RefCell<Option<Also>>> = Rc::default();
    let happens = also.clone();
    room.desk.when_sent(move |desk, count| {
      for event in desk.sent().pop().unwrap() {
        let units = match event {
          Event::Sign(sign) => sign.encode_utf16(&mut [0; 2]).to_vec(),
          Event::Half(unit) => vec![unit],
          Event::Press(VK_RETURN) => {
            post_with(field, COMES_TO_A_KEY, 1);
            continue;
          }
          _ => continue,
        };
        for unit in units {
          last_sent.store(unit, Ordering::SeqCst);
          post_with(field, COMES_TO_A_KEY, 0);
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
    }
  }

  fn also_when_sent(&self, happens: impl Fn(&MadeUpDesk, usize) + 'static) {
    *self.also.borrow_mut() = Some(Box::new(happens));
  }

  fn read(&self) -> String {
    String::from_utf16_lossy(&self.read.lock().unwrap())
  }
}

fn is_blocked_at_the_second(count: usize) -> Duration {
  if count == 1 { BLOCKED } else { Duration::ZERO }
}

#[test]
fn hands_write_exactly_into_an_app_that_is_behind() {
  let behind = Behind::new(|count| {
    Duration::from_millis(match count {
      0..3 => 300,
      _ if count % 40 == 0 => 120,
      _ => 0,
    })
  });
  let line = "Ferries from Wyk (Föhr) – 12,50 € each way — “Größe”, ÄÖÜ äöü ß, a boat ⛴ and a wave 🌊😀!";
  let text = [line; 3].join("\n");
  assert_eq!(behind.room.act(write(&text)), done(Way::Real, true));
  assert_eq!(behind.read(), text);
}

#[test]
fn hands_write_exactly_into_an_app_that_is_slow_at_each_key() {
  let behind = Behind::new(|_| Duration::from_millis(40));
  assert_eq!(behind.room.act(write("Größe 😀 in €")), done(Way::Real, true));
  assert_eq!(behind.read(), "Größe 😀 in €");
}

#[test]
fn hands_stop_while_they_wait_for_an_app_that_is_behind() {
  let behind = Behind::new(is_blocked_at_the_second);
  let (room, stop) = (&behind.room, behind.room.call.stop.clone());
  let presses_esc = thread::spawn(move || {
    thread::sleep(Duration::from_millis(500));
    stop.now(Why::Esc);
  });
  let began = Instant::now();
  assert_eq!(room.act(write("abcd")), Err(Trouble::Stopped(Why::Esc)));
  assert!(began.elapsed() < BLOCKED, "{:?}", began.elapsed());
  assert_eq!(room.desk.typed(), "ab");
  presses_esc.join().unwrap();
}

#[test]
fn hands_leave_the_person_who_clicks_while_an_app_is_behind() {
  let behind = Behind::new(is_blocked_at_the_second);
  let (room, world, window) = (&behind.room, behind.room.world.clone(), behind.room.window.clone());
  behind.also_when_sent(move |desk, count| {
    if count == 2 {
      desk.person_clicks(window.handle);
      world.removes(&window, "focus");
    }
  });
  let began = Instant::now();
  let moved = why(room.act(write("abcd")));
  assert!(
    moved.contains("another place") && moved.contains("2 of the 4 signs"),
    "{moved}"
  );
  assert!(began.elapsed() < BLOCKED, "{:?}", began.elapsed());
  assert_eq!(room.desk.typed(), "ab");
}

#[test]
fn hands_say_how_far_they_came_when_an_app_hangs() {
  let behind = Behind::new(|count| if count == 1 { BLOCKED * 3 } else { Duration::ZERO });
  let began = Instant::now();
  let hangs = why(behind.room.act(write("abcd")));
  assert!(
    hangs.contains("does not answer") && hangs.contains("2 of the 4 signs"),
    "{hangs}"
  );
  assert!(began.elapsed() < Duration::from_secs(9), "{:?}", began.elapsed());
  assert_eq!(behind.room.desk.typed(), "ab");
}
