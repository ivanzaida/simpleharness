use std::cell::OnceCell;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread;

use jiff::{Timestamp, ZonedDateTime};
use tokio::sync::watch;
use windows_sys::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WAIT_FAILED, WAIT_OBJECT_0, WPARAM};
use windows_sys::Win32::System::Threading::{CreateWaitableTimerExW, INFINITE, SetWaitableTimer, TIMER_ALL_ACCESS};
use windows_sys::Win32::UI::WindowsAndMessaging::{
  CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, MSG, MWMO_INPUTAVAILABLE,
  MsgWaitForMultipleObjectsEx, PBT_APMRESUMEAUTOMATIC, PM_REMOVE, PeekMessageW, QS_ALLINPUT, RegisterClassW,
  WM_POWERBROADCAST, WM_SETTINGCHANGE, WM_TIMECHANGE, WNDCLASSW,
};
use windows_sys::core::PCWSTR;
use windows_sys::w;

use super::Clock;

/// A FILETIME counts from 1601.
const BEFORE_1970: i128 = 116_444_736_000_000_000;
const AT_ONCE: i64 = 1;

const NAME: PCWSTR = w!("simpleharness clock");

/// Since Windows 8 a timeout stands still while the computer sleeps, and so does every timer of the runtime. A waitable timer
/// that was given a time of day does not: Windows signals it when the clock comes to that time, or as soon as the computer is
/// awake if that was in its sleep, and moves it when the clock is set. That the clock or its zone was set, Windows tells only to
/// windows, so there is one that is never shown.
#[derive(Default)]
pub struct WindowsClock {
  tells: watch::Sender<()>,
  /// Only once somebody waits for a time.
  watcher: OnceLock<Option<Watcher>>,
}

struct Watcher {
  timer: Arc<OwnedHandle>,
  is_over: Arc<AtomicBool>,
}

impl Clock for WindowsClock {
  fn now(&self) -> ZonedDateTime {
    ZonedDateTime::now()
  }

  fn follow(&self) -> watch::Receiver<()> {
    self.tells.subscribe()
  }

  fn wakes_at(&self, time: Timestamp) {
    let watcher = self.watcher.get_or_init(|| {
      let begun = Watcher::begin(self.tells.clone());
      begun
        .inspect_err(|error| tracing::error!(%error, "nobody watches the clock, and nothing goes at its time"))
        .ok()
    });
    let Some(watcher) = watcher else { return };
    let due = i64::try_from(time.as_nanosecond() / 100 + BEFORE_1970).unwrap_or(i64::MAX);
    if let Err(error) = watcher.set(due.max(AT_ONCE)) {
      tracing::error!(%error, "Windows does not take a time to wake at");
    }
  }
}

impl Watcher {
  fn begin(tells: watch::Sender<()>) -> io::Result<Self> {
    // SAFETY: no pointer in it is used, and the handle that comes back is ours alone.
    let timer = unsafe {
      let timer = CreateWaitableTimerExW(null(), null(), 0, TIMER_ALL_ACCESS);
      if timer.is_null() {
        return Err(io::Error::last_os_error());
      }
      Arc::new(OwnedHandle::from_raw_handle(timer))
    };
    let is_over = Arc::<AtomicBool>::default();
    let (own, ends) = (timer.clone(), is_over.clone());
    thread::Builder::new().name("clock".into()).spawn(move || {
      let window = listen(&tells);
      if let Err(error) = &window {
        tracing::error!(%error, "nobody hears whether the clock was set");
      }
      if let Err(error) = watch(&own, &ends, &tells) {
        tracing::error!(%error, "the clock is no longer watched");
      }
      if let Ok(window) = window {
        // SAFETY: it was made by this thread, and nobody else knows it.
        unsafe { DestroyWindow(window) };
      }
    })?;
    Ok(Self { timer, is_over })
  }

  fn set(&self, due: i64) -> io::Result<()> {
    // SAFETY: the handle is open as long as we are, and `due` is there for the call. Without `fResume` it wakes no computer.
    let is_set = unsafe { SetWaitableTimer(self.timer.as_raw_handle() as HANDLE, &due, 0, None, null(), 0) };
    match is_set {
      0 => Err(io::Error::last_os_error()),
      _ => Ok(()),
    }
  }
}

impl Drop for Watcher {
  fn drop(&mut self) {
    self.is_over.store(true, Ordering::Release);
    let _ = self.set(AT_ONCE);
  }
}

thread_local! {
  static TELLS: OnceCell<watch::Sender<()>> = const { OnceCell::new() };
}

fn listen(tells: &watch::Sender<()>) -> io::Result<HWND> {
  let _ = TELLS.with(|own| own.set(tells.clone()));
  let class = WNDCLASSW {
    lpfnWndProc: Some(hears),
    lpszClassName: NAME,
    ..WNDCLASSW::default()
  };
  // SAFETY: the name is a constant, `class` is there for the call, and `hears` is there as long as the program. If the class is
  // there already, it is this one.
  let window = unsafe {
    RegisterClassW(&class);
    // Not one for messages only: what Windows tells to all windows does not come there.
    CreateWindowExW(0, NAME, NAME, 0, 0, 0, 0, 0, null_mut(), null_mut(), null_mut(), null())
  };
  match window.is_null() {
    true => Err(io::Error::last_os_error()),
    false => Ok(window),
  }
}

/// Whoever tells something to all windows waits for ours, so its thread does nothing else.
fn watch(timer: &OwnedHandle, is_over: &AtomicBool, tells: &watch::Sender<()>) -> io::Result<()> {
  let handle = timer.as_raw_handle() as HANDLE;
  loop {
    // SAFETY: `handle` is the one that it is said to have, and it stays open meanwhile.
    let woken = unsafe { MsgWaitForMultipleObjectsEx(1, &handle, INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
    match woken {
      WAIT_FAILED => return Err(io::Error::last_os_error()),
      WAIT_OBJECT_0 if is_over.load(Ordering::Acquire) => return Ok(()),
      WAIT_OBJECT_0 => tells.send_replace(()),
      _ => {}
    }
    let mut message = MSG::default();
    // SAFETY: `message` can be written to and read for as long as each call lasts.
    while unsafe { PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) } != 0 {
      unsafe { DispatchMessageW(&message) };
    }
  }
}

unsafe extern "system" fn hears(window: HWND, message: u32, wide: WPARAM, long: LPARAM) -> LRESULT {
  let is_set = matches!(message, WM_TIMECHANGE | WM_SETTINGCHANGE);
  let is_awake = message == WM_POWERBROADCAST && wide == PBT_APMRESUMEAUTOMATIC as usize;
  if is_set || is_awake {
    // It would be up to five minutes old.
    jiff::tz::reset_system_time_zone_cache();
    TELLS.with(|tells| tells.get().map(|tells| tells.send_replace(())));
  }
  // SAFETY: these are what Windows has given us.
  unsafe { DefWindowProcW(window, message, wide, long) }
}

#[cfg(test)]
mod tests {
  use std::time::Duration;

  use jiff::SignedDuration;
  use tokio::time::{Instant, timeout};
  use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetWindowThreadProcessId, IsWindowVisible, SendMessageW,
  };

  use super::*;

  const SOON: Duration = Duration::from_secs(30);

  fn own_windows() -> Vec<HWND> {
    let (mut windows, mut last) = (Vec::new(), null_mut());
    loop {
      // SAFETY: the name is a constant, and `process` can be written to during the call.
      unsafe {
        last = FindWindowExW(null_mut(), last, NAME, null());
        if last.is_null() {
          return windows;
        }
        let mut process = 0;
        GetWindowThreadProcessId(last, &mut process);
        if process == std::process::id() {
          windows.push(last);
        }
      }
    }
  }

  /// One test, for each window of this program with that name counts here.
  #[tokio::test]
  async fn later_the_clock_of_windows_wakes_at_a_time_and_when_it_is_set() {
    let clock = WindowsClock::default();
    let mut news = clock.follow();
    let begun = Instant::now();
    let soon = clock.now().timestamp() + SignedDuration::from_millis(300);
    clock.wakes_at(soon);
    timeout(SOON, news.changed()).await.expect("it wakes").unwrap();
    assert!(begun.elapsed() >= Duration::from_millis(250));
    assert!(clock.now().timestamp() >= soon);

    // What is over wakes at once, as after a sleep.
    clock.wakes_at(clock.now().timestamp() - SignedDuration::from_hours(1));
    timeout(SOON, news.changed()).await.expect("it wakes").unwrap();

    clock.wakes_at(Timestamp::MAX);
    let [window] = own_windows()[..] else { panic!() };
    let asleep = |message, wide| {
      let window = window as usize;
      // SAFETY: no pointer is handed over. Only our own window hears it.
      tokio::task::spawn_blocking(move || unsafe { SendMessageW(window as HWND, message, wide, 0) })
    };
    // SAFETY: it only takes the window.
    assert_eq!(unsafe { IsWindowVisible(window) }, 0);
    for (message, wide) in [
      (WM_TIMECHANGE, 0),
      (WM_SETTINGCHANGE, 0),
      (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC as usize),
    ] {
      asleep(message, wide).await.unwrap();
      timeout(SOON, news.changed()).await.expect("it hears it").unwrap();
    }
    drop(clock);
    let gone = async {
      while !own_windows().is_empty() {
        tokio::task::yield_now().await;
      }
    };
    timeout(SOON, gone).await.expect("nothing of it is left");
  }
}
