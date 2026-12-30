use windows::Win32::Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, HANDLE, POINT};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromPoint};
use windows::Win32::Security::{
  GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
  TokenIntegrityLevel,
};
use windows::Win32::System::Threading::{
  GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::WindowsAndMessaging::{GetShellWindow, SW_SHOWNOACTIVATE, ShowWindowAsync, WS_EX_NOACTIVATE};
use windows::core;

use crate::hands::window::{
  class, extended_style, is_cloaked, is_minimized, is_visible, keyboard_in, process_of, thread_of,
};
use crate::hands::{Handle, Point, Trouble};

pub const ABOVE_US: &str = "runs as administrator, and Windows lets nobody else into its windows";
/// Those of Windows that do not say so themselves: menus, and the lists of combo boxes.
const NEVER_IN_FRONT: [&str; 2] = ["#32768", "combolbox"];
/// An app has a window of this class too, but inside of a frame that comes to the front in its place.
const START_MENU_AND_SEARCH: &str = "windows.ui.core.corewindow";
const TASKBARS_AND_ALT_TAB: [&str; 4] = [
  "shell_traywnd",
  "shell_secondarytraywnd",
  "xamlexplorerhostislandwindow",
  "multitaskingviewframe",
];

/// Not while a dialog in front of it waits for its answer.
pub fn is_enabled(window: Handle) -> bool {
  // SAFETY: a window that is gone is not.
  unsafe { IsWindowEnabled(window.into()) }.as_bool()
}

pub fn is_put_away(window: Handle) -> bool {
  !is_open(window) || is_cloaked(window)
}

/// Also if that is on another desktop.
pub fn is_open(window: Handle) -> bool {
  is_visible(window) && !is_minimized(window)
}

pub fn show(window: Handle) {
  // SAFETY: it does not wait for the window, which can be gone.
  let _ = unsafe { ShowWindowAsync(window.into(), SW_SHOWNOACTIVATE) };
}

pub fn leads_elsewhere(window: Handle) -> bool {
  let class = class(window);
  class == START_MENU_AND_SEARCH || TASKBARS_AND_ALT_TAB.contains(&&*class)
}

pub fn is_on_a_screen(point: Point) -> bool {
  let at = POINT { x: point.x, y: point.y };
  // SAFETY: it only asks which monitor is there.
  !unsafe { MonitorFromPoint(at, MONITOR_DEFAULTTONULL) }.is_invalid()
}

/// The desktop, the taskbar and all folders are of one process.
pub fn is_of_the_shell(window: Handle, process: u32) -> bool {
  // SAFETY: it only asks. Without a shell there is none.
  let shell = unsafe { GetShellWindow() };
  process != 0 && process == process_of(shell.into()) || class(window) == START_MENU_AND_SEARCH
}

/// A menu or a list that has dropped down never is the one in front: the window is that has opened it.
pub fn goes_in_front(window: Handle) -> Handle {
  let is_never = extended_style(window).contains(WS_EX_NOACTIVATE) || NEVER_IN_FRONT.contains(&&*class(window));
  let active = keyboard_in(thread_of(window)).and_then(|keyboard| keyboard.active);
  active.filter(|_| is_never).unwrap_or(window)
}

/// Windows drops what we send to a program with more rights than ours, and says nothing.
pub fn is_above_us(window: Handle) -> Result<bool, Trouble> {
  is_process_above_us(process_of(window))
}

fn is_process_above_us(process: u32) -> Result<bool, Trouble> {
  // SAFETY: the process is only asked, and closed again.
  let its = unsafe {
    match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) {
      Err(error) if error.code() == ERROR_INVALID_PARAMETER.to_hresult() => return Err(Trouble::Closed),
      Err(_) => return Ok(true),
      Ok(process) => {
        let its = level(process);
        let _ = CloseHandle(process);
        its
      }
    }
  };
  // SAFETY: we may always ask about ourselves, and what stands for us is not closed.
  let ours = unsafe { level(GetCurrentProcess()) }.unwrap_or(0);
  // One that does not even say how high it stands does so because it is above us.
  Ok(its.map_or(true, |its| its > ours))
}

/// SAFETY: `process` has to be open.
unsafe fn level(process: HANDLE) -> core::Result<u32> {
  let mut token = HANDLE::default();
  // `u64`, so that it stands where the label may stand. The label points into it.
  let mut label = [0_u64; 16];
  // SAFETY: Windows writes no further than `label` is long, and the label is only read while it lives.
  unsafe {
    OpenProcessToken(process, TOKEN_QUERY, &mut token)?;
    let mut length = 0;
    let asked = GetTokenInformation(
      token,
      TokenIntegrityLevel,
      Some(label.as_mut_ptr().cast()),
      size_of_val(&label) as u32,
      &mut length,
    );
    let _ = CloseHandle(token);
    asked?;
    let sid = (*label.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
    let last = u32::from(*GetSidSubAuthorityCount(sid)).saturating_sub(1);
    Ok(*GetSidSubAuthority(sid, last))
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn hands_know_who_stands_above_them() {
    assert_eq!(is_process_above_us(std::process::id()), Ok(false));
    // The one of Windows itself, which is always there.
    assert_eq!(is_process_above_us(4), Ok(true));
    // No process has a number that cannot be divided by four.
    assert_eq!(is_process_above_us(u32::MAX - 4), Err(Trouble::Closed));
  }
}
