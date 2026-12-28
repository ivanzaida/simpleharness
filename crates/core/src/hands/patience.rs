use std::ops::Deref;
use std::panic::resume_unwind;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SUCCESS, GetLastError, LPARAM, SetLastError, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
  IsHungAppWindow, SMTO_ABORTIFHUNG, SMTO_ERRORONEXIT, SendMessageTimeoutW, WM_NULL,
};

use super::{Handle, Stop, Trouble, window};

pub const LONGEST_ANSWER: Duration = Duration::from_secs(5);
/// Nothing ends a call to Windows that waits for an app, so none waits longer than this without a look at the stop.
const AT_ONCE: Duration = Duration::from_millis(500);
const BEAT: Duration = Duration::from_millis(50);

/// `false` if it hangs. One that runs as administrator may not be asked, and passes.
pub fn answers(window: Handle, stop: &Stop) -> Result<bool, Trouble> {
  let ends = Instant::now() + LONGEST_ANSWER;
  loop {
    stop.check()?;
    if is_answered_within(AT_ONCE, window) {
      return Ok(true);
    }
    if !window::exists(window) {
      return Err(Trouble::Closed);
    }
    // SAFETY: it only asks.
    if Instant::now() >= ends || unsafe { IsHungAppWindow(window.into()) }.as_bool() {
      return Ok(false);
    }
    stop.wait(BEAT)?;
  }
}

/// As with [`answers`], one that may not be asked passes.
pub fn is_answered_within(limit: Duration, window: Handle) -> bool {
  let (nothing, flags) = ((WPARAM(0), LPARAM(0)), SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT);
  let limit = limit.as_millis() as u32;
  // SAFETY: the message says nothing, and a window that is gone is an error like any other.
  unsafe {
    // For an app that hangs Windows can leave the error of an earlier call as it was.
    SetLastError(ERROR_SUCCESS);
    let answer = SendMessageTimeoutW(window.into(), WM_NULL, nothing.0, nothing.1, flags, limit, None);
    answer.0 != 0 || GetLastError() == ERROR_ACCESS_DENIED
  }
}

/// Some apps answer only once the dialog is closed that they have opened, and nothing ends a call that waits for another
/// program. So a thread of its own makes it, which is left behind when it takes too long.
pub struct Aside<T> {
  answer: Receiver<T>,
  asks: Option<JoinHandle<()>>,
}

pub fn aside<T: Send + 'static>(ask: impl FnOnce() -> T + Send + 'static) -> Aside<T> {
  let (tell, answer) = mpsc::channel();
  let asks = thread::spawn(move || {
    let _ = tell.send(ask());
  });
  Aside {
    answer,
    asks: Some(asks),
  }
}

impl<T> Aside<T> {
  pub fn wait(&mut self, limit: Duration) -> Option<T> {
    match self.answer.recv_timeout(limit) {
      Ok(answer) => Some(answer),
      Err(RecvTimeoutError::Timeout) => None,
      Err(RecvTimeoutError::Disconnected) => match self.asks.take().map(JoinHandle::join) {
        Some(Err(panic)) => resume_unwind(panic),
        _ => None,
      },
    }
  }
}

/// `None` as well if the call is stopped before there is an answer.
pub fn within<T: Send + 'static>(limit: Duration, stop: &Stop, ask: impl FnOnce() -> T + Send + 'static) -> Option<T> {
  stop.check().ok()?;
  let ends = Instant::now() + limit;
  let mut asked = aside(ask);
  loop {
    let left = ends.saturating_duration_since(Instant::now());
    let answer = asked.wait(BEAT.min(left));
    if answer.is_some() || left.is_zero() || stop.check().is_err() {
      return answer;
    }
  }
}

/// For what COM and Windows give. All threads of the hands are in the apartment for many threads, and there any of them may
/// use it, also two at once.
#[derive(Clone)]
pub struct Free<T>(T);

// SAFETY: as said above. The one thread that is in an apartment of its own, in `look/installed.rs`, gives away only texts.
unsafe impl<T> Send for Free<T> {}
// SAFETY: as above.
unsafe impl<T> Sync for Free<T> {}

impl<T> Free<T> {
  pub fn new(value: T) -> Self {
    Self(value)
  }

  pub fn take(self) -> T {
    self.0
  }
}

impl<T> Deref for Free<T> {
  type Target = T;

  fn deref(&self) -> &T {
    &self.0
  }
}

#[cfg(test)]
mod tests {
  use super::super::Why;
  use super::*;

  const MINUTE: Duration = Duration::from_secs(60);

  #[test]
  fn hands_leave_behind_what_takes_too_long() {
    let (_hold, held) = mpsc::channel::<()>();
    let (began, short) = (Instant::now(), Duration::from_millis(50));
    let never = Stop::never();
    assert_eq!(within(short, &never, move || held.recv().is_ok()), None);
    assert!(began.elapsed() < MINUTE);
    assert_eq!(within(MINUTE, &never, || 7), Some(7));
  }

  #[test]
  fn hands_wait_for_no_app_once_the_call_is_stopped() {
    let (_hold, held) = mpsc::channel::<()>();
    let stop = Stop::never();
    let (hook, (tell, begun)) = (stop.clone(), mpsc::channel());
    let presses_esc = thread::spawn(move || {
      begun.recv().unwrap();
      hook.now(Why::Esc);
    });
    let began = Instant::now();
    let asks = move || {
      tell.send(()).unwrap();
      held.recv().is_ok()
    };
    assert_eq!(within(MINUTE, &stop, asks), None);
    presses_esc.join().unwrap();
    assert_eq!(within(MINUTE, &stop, || panic!("nobody is asked any more")), None::<()>);
    assert!(began.elapsed() < MINUTE / 2);
  }

  #[test]
  #[should_panic(expected = "a fault of ours")]
  fn hands_do_not_take_a_fault_of_ours_for_an_app_that_hangs() {
    within(MINUTE, &Stop::never(), || panic!("a fault of ours"));
  }
}
