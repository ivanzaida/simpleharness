use std::cell::Cell;
use std::ptr::null_mut;
use std::sync::Once;
use std::time::Duration;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
  CreateWindowExW, DefWindowProcW, HWND_MESSAGE, KillTimer, PostMessageW, RegisterClassW, SetTimer, WM_APP, WM_TIMER,
  WNDCLASSW,
};

use super::{Comes, Reads};
use crate::on_screen::desktop::wide;

const CLASS: &str = "simpleharness.on-screen";
const HAS_WORDS: u32 = WM_APP;

thread_local! {
  static READS: Cell<Option<Reads>> = const { Cell::new(None) };
}

/// A window that nobody sees and that only takes messages, for the thread that has made it.
pub struct Reader(HWND);

#[derive(Clone)]
pub struct Bell(isize);

impl Reader {
  pub fn begin(reads: Reads) -> Self {
    static REGISTERED: Once = Once::new();
    READS.set(Some(reads));
    let class = wide(CLASS);
    // SAFETY: the name ends with a zero, and the function stays for as long as the program.
    unsafe {
      REGISTERED.call_once(|| {
        let about = WNDCLASSW {
          lpfnWndProc: Some(hears),
          lpszClassName: class.as_ptr(),
          ..Default::default()
        };
        RegisterClassW(&about);
      });
      let (class, nothing) = (class.as_ptr(), null_mut());
      let reader = CreateWindowExW(0, class, class, 0, 0, 0, 0, 0, HWND_MESSAGE, nothing, nothing, nothing);
      assert!(!reader.is_null(), "Windows makes a window that only takes messages");
      Self(reader)
    }
  }

  pub fn bell(&self) -> Bell {
    Bell(self.0 as isize)
  }

  pub fn every(&self, timer: usize, time: Option<Duration>) {
    // SAFETY: the window is one of this thread.
    unsafe {
      match time {
        Some(time) => {
          SetTimer(self.0, timer, time.as_millis() as u32, None);
        }
        None => {
          KillTimer(self.0, timer);
        }
      }
    }
  }
}

impl Bell {
  pub fn rings(&self) {
    // SAFETY: no pointer is handed over, and once the window has gone it is an error like any other.
    unsafe {
      PostMessageW(self.0 as HWND, HAS_WORDS, 0, 0);
    }
  }
}

unsafe extern "system" fn hears(window: HWND, message: u32, with: WPARAM, and: LPARAM) -> LRESULT {
  let comes = match message {
    HAS_WORDS => Comes::Words,
    WM_TIMER => Comes::Time(with),
    // SAFETY: it is what Windows has given to us.
    _ => return unsafe { DefWindowProcW(window, message, with, and) },
  };
  if let Some(reads) = READS.get() {
    reads(comes);
  }
  0
}
