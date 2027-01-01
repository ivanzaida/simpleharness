use std::mem;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::desk::{Came, Hit, Touches};
#[cfg(windows)]
use super::keys::CapsLock;
use super::keys::Key;
use crate::hands::{Handle, SYSTEM, Stop, Trouble, Why, window};

#[cfg_attr(windows, path = "person/windows.rs")]
#[cfg_attr(target_os = "macos", path = "person/mac.rs")]
mod system;

use system::{Ear, idle_so_far, is_held};

/// What we send carries it. All else is the person's, also what other programs send, for that may be a remote control or
/// the keyboard on the screen.
pub const OURS: usize = 0x5348_4E44;

pub struct Person {
  heard: Arc<Heard>,
  hears_since: Instant,
  ear: Option<Ear>,
}

struct Heard {
  stop: Stop,
  /// Not before we use the mouse and keyboard too, for until then they press Esc in their own apps.
  is_esc_for_us: AtomicBool,
  since: Mutex<Since>,
  in_front: fn() -> Option<Handle>,
}

struct Since {
  last: Instant,
  touches: Touches,
  hits: Vec<Hit>,
  #[cfg(windows)]
  caps_lock: CapsLock,
  #[cfg(windows)]
  agent_holds_alt: bool,
  #[cfg(windows)]
  person_holds_alt: bool,
  front: Option<Handle>,
  fronts: Vec<Came>,
}

impl Since {
  fn new(last: Instant) -> Self {
    Self {
      last,
      touches: Touches::default(),
      hits: Vec::new(),
      #[cfg(windows)]
      caps_lock: CapsLock::default(),
      #[cfg(windows)]
      agent_holds_alt: false,
      #[cfg(windows)]
      person_holds_alt: false,
      front: None,
      fronts: Vec::new(),
    }
  }

  fn is_hit(&mut self, window: Handle, when: Instant) -> Hit {
    let hit = Hit::on(window, when);
    self.hits.retain(|other| other.window != hit.window);
    self.hits.push(hit);
    hit
  }

  #[cfg(windows)]
  fn sees_alt(&mut self, mark: usize, is_pressed: bool) {
    match mark == OURS {
      true => self.agent_holds_alt = is_pressed,
      false => self.person_holds_alt = is_pressed,
    }
  }

  fn comes_to_the_front(&mut self, window: Handle) {
    if self.front.replace(window) != Some(window) {
      self.fronts.push(Came::now(window, Instant::now(), self.touches));
    }
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Touch {
  Mouse,
  Click(Handle),
  Key(Handle),
  Command(Handle),
  Switch,
  Esc(Handle),
  Other,
}

impl Heard {
  fn hears(&self, mark: usize, touch: Touch) {
    if mark == OURS {
      return;
    }
    let mut since = self.since();
    let now = Instant::now();
    since.last = now;
    let hit = match touch {
      Touch::Click(window) | Touch::Key(window) | Touch::Command(window) | Touch::Esc(window) => {
        Some(since.is_hit(window, now))
      }
      Touch::Mouse | Touch::Switch | Touch::Other => None,
    };
    let touches = &mut since.touches;
    match touch {
      Touch::Mouse => touches.mouse = Some(now),
      Touch::Click(_) => {
        touches.mouse = Some(now);
        touches.click = hit;
      }
      Touch::Key(_) => touches.key = Some(now),
      Touch::Command(_) => {
        touches.key = Some(now);
        touches.command = hit;
      }
      Touch::Switch => touches.window_switch = Some(now),
      Touch::Esc(_) if self.is_esc_for_us.load(Ordering::Relaxed) => self.stop.now(Why::Esc),
      Touch::Esc(_) | Touch::Other => {}
    }
  }

  fn looks_at_the_front(&self) {
    let mut since = self.since();
    if let Some(front) = (self.in_front)() {
      since.comes_to_the_front(front);
    }
  }

  fn since(&self) -> MutexGuard<'_, Since> {
    self.since.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

impl Person {
  pub fn listen(stop: Stop) -> Result<Self, Trouble> {
    let now = Instant::now();
    let heard = Arc::new(Heard {
      stop,
      is_esc_for_us: AtomicBool::new(false),
      since: Mutex::new(Since::new(now.checked_sub(idle_so_far()).unwrap_or(now))),
      in_front: window::front,
    });
    match Ear::opens(heard.clone()) {
      Some(ear) => Ok(Self {
        heard,
        hears_since: Instant::now(),
        ear: Some(ear),
      }),
      None => Err(Trouble::Refused(format!(
        "{SYSTEM} does not let us hear what the user does, such as whether they press Esc, so their mouse and keyboard are \
         left alone."
      ))),
    }
  }

  pub fn ends_the_call_by_esc(&self) {
    self.heard.is_esc_for_us.store(true, Ordering::Relaxed);
  }

  pub fn touches(&self) -> Touches {
    self.heard.since().touches
  }

  /// Also if nobody has listened from then on.
  pub fn can_have_been_in(&self, window: Handle, since: Instant) -> bool {
    let hits = &self.heard.since().hits;
    since < self.hears_since || hits.iter().any(|hit| hit.when >= since && hit.is_in_the_app_of(window))
  }

  #[cfg(windows)]
  pub fn caps_lock(&self) -> CapsLock {
    self.heard.since().caps_lock
  }

  pub fn fronts(&self) -> Vec<Came> {
    let mut since = self.heard.since();
    let front = (self.heard.in_front)();
    let now = front.map(|front| {
      since.comes_to_the_front(front);
      Came::now(front, Instant::now(), since.touches)
    });
    mem::take(&mut since.fronts).into_iter().chain(now).collect()
  }

  pub fn idle(&self, ours: Option<Key>) -> Duration {
    match is_held(ours) {
      true => Duration::ZERO,
      false => self.heard.since().last.elapsed(),
    }
  }
}

#[cfg(test)]
impl Person {
  pub fn without_hooks(stop: Stop) -> Self {
    let now = Instant::now();
    let heard = Heard {
      stop,
      is_esc_for_us: AtomicBool::new(false),
      since: Mutex::new(Since::new(now)),
      in_front: || None,
    };
    Self {
      heard: Arc::new(heard),
      hears_since: now,
      ear: None,
    }
  }
}

impl Drop for Person {
  fn drop(&mut self) {
    self.heard.is_esc_for_us.store(false, Ordering::Relaxed);
    if let Some(ear) = self.ear.take() {
      ear.closes();
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  const LONG: Duration = Duration::from_secs(60);

  #[test]
  fn hands_leave_esc_to_the_new_owner_while_the_first_chat_is_still_open() {
    let listening = || Person::without_hooks(Stop::after(LONG));
    let (first, second) = (listening(), listening());
    first.ends_the_call_by_esc();
    let earlier = first.heard.clone();
    drop(first);
    second.ends_the_call_by_esc();
    earlier.hears(0, Touch::Esc(Handle(0)));
    second.heard.hears(0, Touch::Esc(Handle(0)));
    assert_eq!(earlier.stop.check(), Ok(()));
    assert_eq!(second.heard.stop.check(), Err(Trouble::Stopped(Why::Esc)));
  }

  #[test]
  fn hands_hear_the_person_and_not_themselves() {
    let long_ago = Instant::now().checked_sub(LONG).unwrap();
    let heard = Heard {
      stop: Stop::after(LONG),
      is_esc_for_us: AtomicBool::new(true),
      since: Mutex::new(Since::new(long_ago)),
      in_front: || None,
    };
    let command = Touch::Command(Handle(0));
    let (esc, key) = (Touch::Esc(Handle(0)), Touch::Key(Handle(0)));
    for touch in [esc, Touch::Click(Handle(0)), key, command, Touch::Switch] {
      heard.hears(OURS, touch);
    }
    let touches = heard.since().touches;
    assert_eq!((heard.stop.check(), heard.since().last), (Ok(()), long_ago));
    assert!(touches.click.is_none() && touches.key.or(touches.window_switch).or(touches.mouse).is_none());

    let before = Instant::now();
    heard.hears(0, Touch::Click(Handle(0)));
    let touches = heard.since().touches;
    assert!(heard.since().last >= before);
    assert!(touches.click.is_some() && touches.mouse.is_some() && touches.key.is_none());
    heard.hears(0, command);
    let touches = mem::take(&mut heard.since().touches);
    assert_eq!(touches.command.map(|key| key.when), touches.key);
    heard.is_esc_for_us.store(false, Ordering::Relaxed);
    heard.hears(0, esc);
    assert_eq!(heard.stop.check(), Ok(()));
    heard.is_esc_for_us.store(true, Ordering::Relaxed);
    heard.hears(0, esc);
    assert_eq!(heard.stop.check(), Err(Trouble::Stopped(Why::Esc)));
    assert!(heard.since().touches.key.is_none());
  }

  #[test]
  fn hands_know_in_which_window_the_person_was_also_after_they_went_on() {
    let person = Person::without_hooks(Stop::after(LONG));
    let heard = &person.heard;
    let [first, second, third] = [Handle(4), Handle(8), Handle(12)];
    let began = Instant::now();
    heard.hears(0, Touch::Key(first));
    heard.hears(0, Touch::Click(second));
    heard.hears(OURS, Touch::Key(third));
    heard.hears(0, Touch::Mouse);
    let been_in = |since| [first, second, third].map(|window| person.can_have_been_in(window, since));
    assert_eq!(been_in(began), [true, true, false]);
    assert_eq!(been_in(Instant::now() + LONG), [false; 3]);
  }

  #[test]
  fn hands_note_what_the_person_had_done_when_a_window_came() {
    let mut since = Since::new(Instant::now());
    let [first, second] = [Handle(4), Handle(8)];
    since.comes_to_the_front(first);
    since.touches.window_switch = Some(Instant::now());
    // Windows says it more than once, and only the first time says when it came.
    since.comes_to_the_front(second);
    since.touches.key = Some(Instant::now());
    since.comes_to_the_front(second);
    since.comes_to_the_front(first);
    let had_done = |came: &Came| {
      let touches = came.touches;
      (came.window, touches.window_switch.is_some(), touches.key.is_some())
    };
    let fronts: Vec<_> = since.fronts.iter().map(had_done).collect();
    assert_eq!(
      fronts,
      [(first, false, false), (second, true, false), (first, true, true)]
    );
  }
}
