use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::time::Duration;

use objc2_core_foundation::{
  CFAbsoluteTimeGetCurrent, CFRetained, CFRunLoop, CFRunLoopTimer, CFRunLoopTimerContext, kCFRunLoopCommonModes,
};

use super::{Comes, Reads};
use crate::first_thread;

thread_local! {
  static READS: Cell<Option<Reads>> = const { Cell::new(None) };
}

/// Of the first thread, whose loop also gives lurq what it does.
pub struct Reader(RefCell<HashMap<usize, Timer>>);

#[derive(Clone)]
pub struct Bell;

impl Reader {
  pub fn begin(reads: Reads) -> Self {
    READS.set(Some(reads));
    Self(RefCell::default())
  }

  pub fn bell(&self) -> Bell {
    Bell
  }

  pub fn every(&self, timer: usize, time: Option<Duration>) {
    let mut timers = self.0.borrow_mut();
    timers.remove(&timer);
    if let Some(made) = time.and_then(|time| Timer::every(time, |timer| reads(Comes::Time(timer)), timer)) {
      timers.insert(timer, made);
    }
  }
}

impl Bell {
  pub fn rings(&self) {
    first_thread::does(|| reads(Comes::Words));
  }
}

fn reads(comes: Comes) {
  if let Some(reads) = READS.get() {
    reads(comes);
  }
}

pub struct Timer {
  timer: CFRetained<CFRunLoopTimer>,
  _does: Box<Does>,
}

type Does = (fn(usize), usize);

impl Timer {
  /// On the thread that asks for it.
  pub fn every(time: Duration, does: fn(usize), with: usize) -> Option<Self> {
    let does: Box<Does> = Box::new((does, with));
    let mut about = CFRunLoopTimerContext {
      version: 0,
      info: (&raw const *does).cast_mut().cast(),
      retain: None,
      release: None,
      copyDescription: None,
    };
    let time = time.as_secs_f64();
    // SAFETY: what it is given stays where it is until the timer has ended.
    let timer = unsafe {
      let first = CFAbsoluteTimeGetCurrent() + time;
      CFRunLoopTimer::new(None, first, time, 0, 0, Some(times), &mut about)
    }?;
    // SAFETY: the name is always there.
    CFRunLoop::current()?.add_timer(Some(&timer), unsafe { kCFRunLoopCommonModes });
    Some(Self { timer, _does: does })
  }
}

impl Drop for Timer {
  fn drop(&mut self) {
    self.timer.invalidate();
  }
}

unsafe extern "C-unwind" fn times(_: *mut CFRunLoopTimer, does: *mut c_void) {
  // SAFETY: it is there as long as the timer. What it does can end the timer, so it is taken out before.
  let (does, with) = unsafe { *does.cast::<Does>() };
  does(with);
}
