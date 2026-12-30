//! Whoever may not use other programs is told nothing of their windows. So it is looked at, as often as a picture of a film
//! changes, and only while there is a program to look at.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::time::Duration;

use crate::on_screen::desktop::front_first;
use crate::on_screen::place::Area;
use crate::on_screen::reader::Timer;

type Heard = fn(window: i64, moves: bool);

const LOOKS_EVERY: Duration = Duration::from_millis(33);

#[derive(Default)]
pub struct Ears {
  timer: Option<Timer>,
}

thread_local! {
  static TELLS: Cell<Option<Heard>> = const { Cell::new(None) };
  static BEFORE: RefCell<Vec<(i64, Area)>> = const { RefCell::new(Vec::new()) };
}

impl Ears {
  pub fn listen_to(&mut self, programs: &HashSet<u32>) {
    if programs.is_empty() {
      self.timer = None;
    } else if self.timer.is_none() {
      self.timer = Timer::every(LOOKS_EVERY, |_| looks(), 0);
    }
  }
}

pub fn tell(heard: Heard) {
  TELLS.set(Some(heard));
}

fn looks() {
  let others = front_first().into_iter().filter(|other| !other.is_a_mark);
  let now: Vec<_> = others.map(|other| (other.window, other.place)).collect();
  let has_changed = BEFORE.with_borrow(|before| *before != now);
  if has_changed {
    BEFORE.set(now);
    if let Some(tells) = TELLS.get() {
      tells(0, false);
    }
  }
}
