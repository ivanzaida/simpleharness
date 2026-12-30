use std::time::Instant;

use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SUCCESS, GetLastError, LPARAM, SetLastError, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
  IsHungAppWindow, SMTO_ABORTIFHUNG, SMTO_ERRORONEXIT, SendMessageTimeoutW, WM_NULL,
};

use super::{AT_ONCE, BEAT, LONGEST_ANSWER};
use crate::hands::{Handle, Stop, Trouble, window};

/// `false` if it hangs. One that runs as administrator may not be asked, and passes.
pub fn answers(window: Handle, stop: &Stop) -> Result<bool, Trouble> {
  let ends = Instant::now() + LONGEST_ANSWER;
  loop {
    stop.check()?;
    // SAFETY: the message says nothing, and a window that is gone is an error like any other.
    let is_answered = unsafe {
      let (nothing, flags) = ((WPARAM(0), LPARAM(0)), SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT);
      let limit = AT_ONCE.as_millis() as u32;
      // For an app that hangs Windows can leave the error of an earlier call as it was.
      SetLastError(ERROR_SUCCESS);
      let answer = SendMessageTimeoutW(window.into(), WM_NULL, nothing.0, nothing.1, flags, limit, None);
      answer.0 != 0 || GetLastError() == ERROR_ACCESS_DENIED
    };
    if is_answered {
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
