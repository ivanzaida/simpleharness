use windows::Win32::Foundation::{CloseHandle, E_UNEXPECTED, ERROR_NO_MORE_FILES, POINT};
use windows::Win32::System::Diagnostics::ToolHelp::{
  CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::RemoteDesktop::{
  WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK, WTS_SESSIONSTATE_UNLOCK, WTSFreeMemory, WTSINFOEXW,
  WTSQuerySessionInformationW, WTSSessionInfoEx,
};
use windows::Win32::System::StationsAndDesktops::{
  CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_SWITCHDESKTOP, OpenInputDesktop,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VIRTUAL_KEY, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::{
  GetCursorPos, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetForegroundWindow,
  SystemParametersInfoW, WindowFromPoint,
};
use windows::core::{BOOL, PWSTR};

use super::Desktop;
use crate::hands::act::input;
use crate::hands::act::keys::{Installed, Layout};
use crate::hands::act::person::Person;
use crate::hands::{Handle, Point, window};

const ASKS_ABOUT_RIGHTS: &str = "consent.exe";

fn is_locked() -> windows::core::Result<bool> {
  let mut about = PWSTR::null();
  let mut length = 0;
  // SAFETY: Windows gives its own memory, which is as long as it says and is given back below.
  unsafe {
    WTSQuerySessionInformationW(None, WTS_CURRENT_SESSION, WTSSessionInfoEx, &mut about, &mut length)?;
    if about.is_null() {
      return Err(E_UNEXPECTED.into());
    }
    let is_whole = length as usize >= size_of::<WTSINFOEXW>();
    let about_it = about.0.cast::<WTSINFOEXW>();
    let state = (is_whole && (*about_it).Level == 1).then(|| (*about_it).Data.WTSInfoExLevel1.SessionFlags as u32);
    WTSFreeMemory(about.0.cast());
    match state {
      Some(WTS_SESSIONSTATE_LOCK) => Ok(true),
      Some(WTS_SESSIONSTATE_UNLOCK) => Ok(false),
      _ => Err(E_UNEXPECTED.into()),
    }
  }
}

pub fn desktop() -> Desktop {
  match is_locked() {
    Ok(true) => return Desktop::Locked,
    Ok(false) => {}
    Err(error) => return unavailable(&error),
  }
  // SAFETY: the desktop is only opened, and closed again.
  let input = match unsafe { OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_SWITCHDESKTOP) } {
    Ok(input) => input,
    Err(error) => return unavailable(&error),
  };
  // SAFETY: we have just opened it.
  let _ = unsafe { CloseDesktop(input) };
  match is_running(ASKS_ABOUT_RIGHTS) {
    Ok(true) => Desktop::Consent,
    Ok(false) => Desktop::Free,
    Err(error) => unavailable(&error),
  }
}

fn is_running(program: &str) -> windows::core::Result<bool> {
  let mut process = PROCESSENTRY32W {
    dwSize: size_of::<PROCESSENTRY32W>() as u32,
    ..Default::default()
  };
  // SAFETY: `process` says how large it is, and the list is closed at the end.
  unsafe {
    let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
    let mut next = Process32FirstW(all, &mut process);
    let mut found = false;
    while next.is_ok() && !found {
      let name = process
        .szExeFile
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(process.szExeFile.len());
      found = String::from_utf16_lossy(&process.szExeFile[..name]).eq_ignore_ascii_case(program);
      next = Process32NextW(all, &mut process);
    }
    let _ = CloseHandle(all);
    if !found
      && let Err(error) = next
      && error.code() != ERROR_NO_MORE_FILES.to_hresult()
    {
      return Err(error);
    }
    Ok(found)
  }
}

fn unavailable(error: &windows::core::Error) -> Desktop {
  Desktop::Unavailable(format!("{:?}", error.code()))
}

pub fn bring(window: Handle) {
  // Windows lets the program do it that has sent the last input. This one moves nothing and presses nothing, so it needs
  // nobody's yes: without it an app that we have started would keep the front that is the person's.
  input::nudge();
  // SAFETY: a window that is gone is refused.
  let _ = unsafe { SetForegroundWindow(window.into()) };
}

pub fn window_at(point: Point) -> Option<Handle> {
  // SAFETY: it only asks which window is there.
  window::known(unsafe { WindowFromPoint(POINT { x: point.x, y: point.y }) })
}

pub fn pointer() -> Option<Point> {
  let mut at = POINT::default();
  // SAFETY: `at` lives until it returns.
  unsafe { GetCursorPos(&mut at) }.ok()?;
  Some(Point { x: at.x, y: at.y })
}

pub fn is_modifier_held() -> bool {
  // SAFETY: it only asks for the state of a key.
  let is_down = |key: &VIRTUAL_KEY| unsafe { GetAsyncKeyState(key.0.into()) } < 0;
  [VK_CONTROL, VK_SHIFT, VK_MENU].iter().any(is_down)
}

pub fn has_no_animations() -> bool {
  let mut moves = BOOL(1);
  // SAFETY: Windows writes one number.
  let asked = unsafe {
    SystemParametersInfoW(
      SPI_GETCLIENTAREAANIMATION,
      0,
      Some((&raw mut moves).cast()),
      SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
    )
  };
  asked.is_ok() && !moves.as_bool()
}

pub fn layout(person: &Person, window: Handle) -> Option<Box<dyn Layout>> {
  let layout = Installed::in_thread(window::thread_of(window), person.caps_lock())?;
  Some(Box::new(layout))
}
