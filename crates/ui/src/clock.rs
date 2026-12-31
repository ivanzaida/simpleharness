use std::mem;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use jiff::tz::TimeZone;
use lurq::app::ctx::Ctx;
use lurq::app::events::is_synthetic_input;
use lurq::core::Signal;
use tokio::sync::watch;

const MINUTE: u64 = 60_000;

const GATHER: Duration = Duration::from_millis(16);

/// lurq says when it hands a frame to the thread that draws it, and not when it is on the screen. Nobody reacts to what comes
/// there any faster than this.
const UNTIL_SEEN: Duration = Duration::from_millis(100);

/// Nobody asks for the time or waits in another way, except with a timer of lurq: a test can move no other on.
#[derive(Clone)]
pub struct Clock(Arc<Inner>);

struct Inner {
  time: Time,
  minute: Signal<u64>,
  next_frame: Mutex<Frame>,
  gathering: AtomicUsize,
}

enum Time {
  Real {
    since: Instant,
  },
  Standing {
    moment: watch::Sender<Moment>,
    waited: AtomicU64,
  },
}

struct Moment {
  now: u64,
  zone: TimeZone,
  passed: Duration,
}

#[derive(Clone, Default)]
pub(crate) struct Frame {
  seen_from: Arc<OnceLock<Duration>>,
}

impl Frame {
  pub(crate) fn is_seen_at(&self, passed: Duration) -> bool {
    self.seen_from.get().is_some_and(|from| *from <= passed)
  }
}

impl Clock {
  pub fn real() -> Self {
    Self::with(Time::Real { since: Instant::now() })
  }

  pub fn standing(now: u64, zone: TimeZone) -> Self {
    let passed = Duration::ZERO;
    Self::with(Time::Standing {
      moment: watch::Sender::new(Moment { now, zone, passed }),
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
      next_frame: Mutex::default(),
      gathering: AtomicUsize::new(0),
    }));
    clock.0.minute.set(clock.now() / MINUTE);
    clock
  }

  /// In milliseconds since 1970.
  pub fn now(&self) -> u64 {
    match &self.0.time {
      Time::Real { .. } => {
        let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
      }
      Time::Standing { moment, .. } => moment.borrow().now,
    }
  }

  /// It never goes back, while a person or Windows can set the time of day back.
  pub fn passed(&self) -> Duration {
    match &self.0.time {
      Time::Real { since } => since.elapsed(),
      Time::Standing { moment, .. } => moment.borrow().passed,
    }
  }

  pub(crate) fn press_was_made(&self) -> Duration {
    let waited = match &self.0.time {
      // It comes with no message of Windows, and the last of those can be from long before.
      _ if is_synthetic_input() => 0,
      Time::Real { .. } => waited(),
      Time::Standing { waited, .. } => waited.load(Ordering::Relaxed),
    };
    self.passed().saturating_sub(Duration::from_millis(waited))
  }

  pub(crate) fn next_frame(&self) -> Frame {
    let next = self.0.next_frame.lock().unwrap_or_else(PoisonError::into_inner);
    next.clone()
  }

  /// The window has to say so after each one, for until then nothing that came with it hears a press.
  pub fn frame_is_handed_over(&self) {
    self.next_frame_is_seen_from(self.passed() + UNTIL_SEEN);
  }

  pub fn frame_is_on_the_screen(&self) {
    self.next_frame_is_seen_from(self.passed());
  }

  fn next_frame_is_seen_from(&self, passed: Duration) {
    let mut next = self.0.next_frame.lock().unwrap_or_else(PoisonError::into_inner);
    mem::take(&mut *next).seen_from.get_or_init(|| passed);
  }

  /// Whoever reads this in `render` renders again with each minute.
  pub fn by_the_minute(&self) -> u64 {
    self.0.minute.get();
    self.now()
  }

  pub fn zone(&self) -> TimeZone {
    match &self.0.time {
      Time::Real { .. } => TimeZone::system(),
      Time::Standing { moment, .. } => moment.borrow().zone.clone(),
    }
  }

  /// The time counts from this call on, and not from when a busy thread comes to wait for its end.
  pub fn after(&self, time: Duration) -> impl Future<Output = ()> + Send + use<> {
    let (clock, until, now) = (self.clone(), tokio::time::Instant::now() + time, self.now());
    async move {
      match &clock.0.time {
        Time::Real { .. } => tokio::time::sleep_until(until).await,
        Time::Standing { moment, .. } => {
          let until = now + millis(time);
          // It ends only with its clock, which is held here.
          let _ = moment.subscribe().wait_for(|moment| moment.now >= until).await;
        }
      }
    }
  }

  /// It takes real time in a test too, where the clock stands still.
  pub async fn gather(&self) {
    let _gathering = Gathering::begin(&self.0.gathering);
    tokio::time::sleep(GATHER).await;
  }

  #[cfg(feature = "driven")]
  pub(crate) fn is_gathering(&self) -> bool {
    self.0.gathering.load(Ordering::Acquire) > 0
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
      moment.send_modify(|moment| (moment.now, moment.zone) = (now, zone));
    }
  }

  pub fn pass(&self, time: Duration) {
    if let Time::Standing { moment, .. } = &self.0.time {
      moment.send_modify(|moment| {
        moment.now += millis(time);
        moment.passed += time;
      });
    }
  }

  pub fn presses_have_waited(&self, time: Duration) {
    if let Time::Standing { waited, .. } = &self.0.time {
      waited.store(millis(time), Ordering::Relaxed);
    }
  }
}

struct Gathering<'c>(&'c AtomicUsize);

impl<'c> Gathering<'c> {
  fn begin(gathering: &'c AtomicUsize) -> Self {
    gathering.fetch_add(1, Ordering::Relaxed);
    Self(gathering)
  }
}

impl Drop for Gathering<'_> {
  fn drop(&mut self) {
    self.0.fetch_sub(1, Ordering::Release);
  }
}

#[cfg(windows)]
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

#[cfg(target_os = "macos")]
fn waited() -> u64 {
  use objc2::runtime::AnyObject;
  use objc2::{class, msg_send};

  #[link(name = "AppKit", kind = "framework")]
  unsafe extern "C" {
    static NSApp: *mut AnyObject;
  }
  // SAFETY: AppKit is asked only on the first thread, and no more is read than what it has at this moment.
  let waited: f64 = unsafe {
    let is_first_thread: bool = msg_send![class!(NSThread), isMainThread];
    if !is_first_thread || NSApp.is_null() {
      return 0;
    }
    let event: *mut AnyObject = msg_send![NSApp, currentEvent];
    if event.is_null() {
      return 0;
    }
    let made: f64 = msg_send![event, timestamp];
    let info: *mut AnyObject = msg_send![class!(NSProcessInfo), processInfo];
    let now: f64 = msg_send![info, systemUptime];
    now - made
  };
  millis(Duration::try_from_secs_f64(waited).unwrap_or_default())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn waited() -> u64 {
  0
}

fn millis(time: Duration) -> u64 {
  u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(all(test, windows, feature = "driven"))]
mod tests {
  use std::thread;

  use lurq::app::events::with_synthetic_input;
  use windows_sys::Win32::System::Threading::GetCurrentThreadId;
  use windows_sys::Win32::UI::WindowsAndMessaging::{MSG, PM_REMOVE, PeekMessageW, PostThreadMessageW, WM_APP};

  use super::*;

  #[test]
  fn clock_knows_when_a_press_was_made_that_has_waited() {
    const STEPS: Duration = Duration::from_millis(32);
    let takes_next = || {
      let mut message = MSG::default();
      // SAFETY: `message` can be written to for as long as the call lasts.
      unsafe { PeekMessageW(&raw mut message, std::ptr::null_mut(), WM_APP, WM_APP, PM_REMOVE) != 0 }
    };
    let clock = Clock::real();
    // A thread has no messages before it has asked for one.
    assert!(!takes_next());
    let before = clock.passed();
    // SAFETY: no pointer is handed over.
    let is_posted = unsafe { PostThreadMessageW(GetCurrentThreadId(), WM_APP, 0, 0) != 0 };
    let after = clock.passed();
    assert!(is_posted);
    thread::sleep(Duration::from_millis(200));
    assert!(takes_next());
    let made = clock.press_was_made();
    assert!(
      (before.saturating_sub(STEPS)..=after + STEPS).contains(&made),
      "it was made from {before:?} to {after:?} and not at {made:?}"
    );
    let before = clock.passed();
    let made = with_synthetic_input(|| clock.press_was_made());
    assert!(made >= before, "it comes with no message, and was made at {made:?}");
  }
}
