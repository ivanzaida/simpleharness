use std::mem;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use jiff::tz::TimeZone;
use lurq::app::ctx::Ctx;
use lurq::core::Signal;
use tokio::sync::watch;

const MINUTE: u64 = 60_000;

const GATHER: Duration = Duration::from_millis(16);

/// Nobody asks for the time or waits in another way, except with a timer of lurq: a test can move no other on.
#[derive(Clone)]
pub struct Clock(Arc<Inner>);

struct Inner {
  time: Time,
  minute: Signal<u64>,
  frame: Mutex<Frame>,
}

enum Time {
  Real,
  Standing {
    moment: watch::Sender<(u64, TimeZone)>,
    waited: AtomicU64,
  },
}

/// Holds when it was over, once it is.
pub(crate) type Frame = Arc<OnceLock<u64>>;

impl Clock {
  pub fn real() -> Self {
    Self::with(Time::Real)
  }

  pub fn standing(now: u64, zone: TimeZone) -> Self {
    Self::with(Time::Standing {
      moment: watch::Sender::new((now, zone)),
      waited: AtomicU64::new(0),
    })
  }

  pub fn of(ctx: &mut Ctx) -> Self {
    ctx
      .use_context::<Self>()
      .expect("the outermost component provides what is around the page")
  }

  fn with(time: Time) -> Self {
    let clock = Self(Arc::new(Inner {
      time,
      minute: Signal::new(0),
      frame: Mutex::default(),
    }));
    clock.0.minute.set(clock.now() / MINUTE);
    clock
  }

  /// In milliseconds since 1970.
  pub fn now(&self) -> u64 {
    match &self.0.time {
      Time::Real => {
        let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
      }
      Time::Standing { moment, .. } => moment.borrow().0,
    }
  }

  /// When the press was made that the window is told of just now. It has waited for as long as a frame was drawn before.
  pub(crate) fn press_was_made(&self) -> u64 {
    let waited = match &self.0.time {
      Time::Real => waited(),
      Time::Standing { waited, .. } => waited.load(Ordering::Relaxed),
    };
    self.now().saturating_sub(waited)
  }

  /// The next one to be over.
  pub(crate) fn frame(&self) -> Frame {
    self.0.frame.lock().unwrap_or_else(PoisonError::into_inner).clone()
  }

  /// The window has to say so after each one, or a press reaches what the frame has brought though it was made before.
  pub fn frame_is_over(&self) {
    let frame = mem::take(&mut *self.0.frame.lock().unwrap_or_else(PoisonError::into_inner));
    frame.get_or_init(|| self.now());
  }

  /// Whoever reads this in `render` renders again with each minute.
  pub fn by_the_minute(&self) -> u64 {
    self.0.minute.get();
    self.now()
  }

  pub fn zone(&self) -> TimeZone {
    match &self.0.time {
      Time::Real => TimeZone::system(),
      Time::Standing { moment, .. } => moment.borrow().1.clone(),
    }
  }

  pub async fn after(&self, time: Duration) {
    match &self.0.time {
      Time::Real => tokio::time::sleep(time).await,
      Time::Standing { moment, .. } => {
        let mut moved = moment.subscribe();
        let until = self.now() + millis(time);
        // It ends only with its clock, which is borrowed here.
        let _ = moved.wait_for(|(now, _)| *now >= until).await;
      }
    }
  }

  /// It takes real time in a test too, where the clock stands still.
  pub async fn gather(&self) {
    tokio::time::sleep(GATHER).await;
  }

  pub async fn tick(&self) {
    loop {
      let now = self.now();
      let minute = now / MINUTE;
      if self.0.minute.with_untracked(|before| *before != minute) {
        self.0.minute.set(minute);
      }
      self.after(Duration::from_millis(MINUTE - now % MINUTE)).await;
    }
  }

  pub fn set(&self, now: u64, zone: TimeZone) {
    if let Time::Standing { moment, .. } = &self.0.time {
      moment.send_replace((now, zone));
    }
  }

  pub fn pass(&self, time: Duration) {
    if let Time::Standing { moment, .. } = &self.0.time {
      moment.send_modify(|(now, _)| *now += millis(time));
    }
  }

  /// From now on, each press the window is told of was made so long before.
  pub fn keeps_waiting(&self, time: Duration) {
    if let Time::Standing { waited, .. } = &self.0.time {
      waited.store(millis(time), Ordering::Relaxed);
    }
  }
}

fn waited() -> u64 {
  // Both go on in steps of up to 16 ms, so what is told at once can seem to have waited for one.
  const STEP: u32 = 16;
  // windows-sys is there only for the tests.
  #[link(name = "user32")]
  unsafe extern "system" {
    safe fn GetMessageTime() -> i32;
  }
  #[link(name = "kernel32")]
  unsafe extern "system" {
    safe fn GetTickCount() -> u32;
  }
  let waited = GetTickCount().wrapping_sub(GetMessageTime().cast_unsigned());
  // A message can be given a time that is still to come, and then the difference has turned over.
  let is_wait = (STEP + 1..=u32::MAX / 2).contains(&waited);
  if is_wait { waited.into() } else { 0 }
}

fn millis(time: Duration) -> u64 {
  u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(all(test, feature = "driven"))]
mod tests {
  use std::thread;

  use windows_sys::Win32::System::Threading::GetCurrentThreadId;
  use windows_sys::Win32::UI::WindowsAndMessaging::{MSG, PM_REMOVE, PeekMessageW, PostThreadMessageW, WM_APP};

  use super::*;

  #[test]
  fn clock_knows_when_a_press_was_made_that_has_waited() {
    let takes_next = || {
      let mut message = MSG::default();
      // SAFETY: `message` can be written to for as long as the call lasts.
      unsafe { PeekMessageW(&raw mut message, std::ptr::null_mut(), WM_APP, WM_APP, PM_REMOVE) != 0 }
    };
    let clock = Clock::real();
    // A thread has no messages before it has asked for one.
    assert!(!takes_next());
    let before = clock.now();
    // SAFETY: no pointer is handed over.
    let is_posted = unsafe { PostThreadMessageW(GetCurrentThreadId(), WM_APP, 0, 0) != 0 };
    let after = clock.now();
    assert!(is_posted);
    thread::sleep(Duration::from_millis(200));
    assert!(takes_next());
    let made = clock.press_was_made();
    assert!(
      (before - 32..=after + 32).contains(&made),
      "it was made from {before} to {after} and not at {made}"
    );
  }
}
