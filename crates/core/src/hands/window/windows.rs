use std::iter;
use std::time::Duration;

use jiff::civil::Date;
use simpleharness_link::on_screen::WINDOW_PROPERTY;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::{
  GA_ROOT, GUITHREADINFO, GW_OWNER, GWL_EXSTYLE, GWL_STYLE, GetAncestor, GetCaretBlinkTime, GetClassNameW,
  GetForegroundWindow, GetGUIThreadInfo, GetPropW, GetWindow, GetWindowLongPtrW, GetWindowRect,
  GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, SMTO_ABORTIFHUNG, SMTO_ERRORONEXIT,
  SendMessageTimeoutW, WINDOW_EX_STYLE, WM_GETTEXT, WS_EX_LAYOUTRTL,
};
use windows::core::HSTRING;

use super::{Area, Handle};

/// The slowest that the settings of Windows offer. If nothing blinks at all, Windows says that it takes for ever.
const LONGEST_BLINK: Duration = Duration::from_millis(1200);

impl From<HWND> for Handle {
  fn from(window: HWND) -> Self {
    Self(window.0 as isize)
  }
}

impl From<Handle> for HWND {
  fn from(handle: Handle) -> Self {
    Self(handle.0 as _)
  }
}

pub const MOST_OWNERS: usize = 16;

pub fn known(window: HWND) -> Option<Handle> {
  (!window.is_invalid()).then(|| window.into())
}

pub fn front() -> Option<Handle> {
  // SAFETY: it only asks.
  known(unsafe { GetForegroundWindow() })
}

/// Also while it is hidden.
pub fn exists(window: Handle) -> bool {
  // SAFETY: any number may be asked about.
  unsafe { IsWindow(Some(window.into())) }.as_bool()
}

/// Also while it is minimized, or on another desktop.
pub fn is_visible(window: Handle) -> bool {
  // SAFETY: a window that is gone is not visible.
  unsafe { IsWindowVisible(window.into()) }.as_bool()
}

pub fn is_minimized(window: Handle) -> bool {
  // SAFETY: a window that is gone is not minimized.
  unsafe { IsIconic(window.into()) }.as_bool()
}

/// It counts as visible and is not shown: on another desktop, or the frame of a packaged app that sleeps.
pub fn is_cloaked(window: Handle) -> bool {
  let mut cloaked = 0u32;
  // SAFETY: the value is as large as is said.
  let asked = unsafe {
    let size = size_of_val(&cloaked) as u32;
    DwmGetWindowAttribute(window.into(), DWMWA_CLOAKED, (&raw mut cloaked).cast(), size)
  };
  asked.is_ok() && cloaked != 0
}

pub fn area(place: RECT) -> Area {
  Area {
    x: place.left,
    y: place.top,
    width: place.right - place.left,
    height: place.bottom - place.top,
  }
}

/// Without the edges that Windows adds to it, by which it can be made larger and which nobody sees.
pub fn place_in_sight(window: Handle) -> Area {
  let mut place = RECT::default();
  // SAFETY: the value is as large as is said.
  let frame = unsafe {
    let size = size_of_val(&place) as u32;
    DwmGetWindowAttribute(
      window.into(),
      DWMWA_EXTENDED_FRAME_BOUNDS,
      (&raw mut place).cast(),
      size,
    )
  };
  match frame.is_ok() && place.right > place.left {
    true => area(place),
    false => place_with_edges(window),
  }
}

pub fn place_with_edges(window: Handle) -> Area {
  let mut place = RECT::default();
  // SAFETY: `place` outlives the call. It stays empty for a window that is gone.
  let _ = unsafe { GetWindowRect(window.into(), &mut place) };
  area(place)
}

/// In lower case, for Windows does not tell them apart by it.
pub fn class(window: Handle) -> String {
  let mut name = [0; 256];
  // SAFETY: a window that is gone has none.
  let length = unsafe { GetClassNameW(window.into(), &mut name) };
  String::from_utf16_lossy(&name[..length as usize]).to_lowercase()
}

pub fn iso_date(value: &str) -> Option<Date> {
  if value.len() != 10 {
    return None;
  }
  let date = value.parse::<Date>().ok()?;
  (date.year() >= 1601 && date.to_string() == value).then_some(date)
}

pub fn is_date_picker(window: Handle) -> bool {
  let class = class(window);
  let kind = class
    .strip_prefix("windowsforms10.")
    .and_then(|name| name.split('.').next())
    .unwrap_or(&class);
  kind == "sysdatetimepick32"
}

// A custom yyyy-dd-MM can give the same text. The last field alone need not be a day.
pub fn displayed_date(window: Handle) -> Option<Date> {
  // The checkbox of an optional date occupies the place of the first segment.
  if !is_date_picker(window)
    || style(window) & windows::Win32::UI::Controls::DTS_SHOWNONE != 0
    || extended_style(window).contains(WS_EX_LAYOUTRTL)
  {
    return None;
  }
  let mut text = [0_u16; 12];
  let mut length = 0;
  // SAFETY: Windows marshals WM_GETTEXT across processes. The extra character catches a longer format.
  let ok = unsafe {
    SendMessageTimeoutW(
      window.into(),
      WM_GETTEXT,
      WPARAM(text.len()),
      LPARAM(text.as_mut_ptr() as isize),
      SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
      100,
      Some(&mut length),
    )
  };
  if ok.0 == 0 || length != 10 {
    return None;
  }
  iso_date(&String::from_utf16(&text[..length]).ok()?)
}

pub fn style(window: Handle) -> u32 {
  // SAFETY: a window that is gone has none.
  unsafe { GetWindowLongPtrW(window.into(), GWL_STYLE) as u32 }
}

pub fn extended_style(window: Handle) -> WINDOW_EX_STYLE {
  // SAFETY: a window that is gone has none.
  WINDOW_EX_STYLE(unsafe { GetWindowLongPtrW(window.into(), GWL_EXSTYLE) } as u32)
}

pub fn root(window: Handle) -> Option<Handle> {
  // SAFETY: a window that is gone has none.
  known(unsafe { GetAncestor(window.into(), GA_ROOT) })
}

pub fn shows_an_agent(window: Handle) -> bool {
  let window = root(window).unwrap_or(window);
  // SAFETY: the name ends with a zero, and a window that is gone has no properties.
  !unsafe { GetPropW(window.into(), &HSTRING::from(WINDOW_PROPERTY)) }.is_invalid()
}

pub fn owners_from_the_nearest(window: Handle) -> Vec<Handle> {
  // SAFETY: a window that is gone has none.
  let owner = |window: &Handle| unsafe { GetWindow((*window).into(), GW_OWNER) }.ok().map(Handle::from);
  // Nothing keeps a program from making two windows the owners of each other.
  iter::successors(owner(&window), owner).take(MOST_OWNERS).collect()
}

/// `0` if the window is gone.
pub fn thread_of(window: Handle) -> u32 {
  // SAFETY: a window that is gone has none.
  unsafe { GetWindowThreadProcessId(window.into(), None) }
}

/// `0` if the window is gone.
pub fn process_of(window: Handle) -> u32 {
  let mut process = 0;
  // SAFETY: `process` outlives the call.
  unsafe { GetWindowThreadProcessId(window.into(), Some(&mut process)) };
  process
}

pub struct Keyboard {
  pub menu: Option<Handle>,
  pub focus: Option<Handle>,
  pub active: Option<Handle>,
}

/// `0` stands for the thread of the window in front.
pub fn keyboard_in(thread: u32) -> Option<Keyboard> {
  let mut about = GUITHREADINFO {
    cbSize: size_of::<GUITHREADINFO>() as u32,
    ..Default::default()
  };
  // SAFETY: `about` outlives the call and says how large it is.
  unsafe { GetGUIThreadInfo(thread, &mut about) }.ok()?;
  Some(Keyboard {
    menu: known(about.hwndMenuOwner),
    focus: known(about.hwndFocus),
    active: known(about.hwndActive),
  })
}

pub fn blinks_every() -> Duration {
  // SAFETY: it only asks for a setting.
  Duration::from_millis(unsafe { GetCaretBlinkTime() }.into()).min(LONGEST_BLINK)
}

pub fn fades_to_the_front_within() -> Duration {
  Duration::ZERO
}
