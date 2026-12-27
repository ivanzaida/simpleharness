use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, POINT};
use windows::Win32::System::Diagnostics::ToolHelp::{
  CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::RemoteDesktop::{
  WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK, WTSFreeMemory, WTSINFOEXW, WTSQuerySessionInformationW, WTSSessionInfoEx,
};
use windows::Win32::System::StationsAndDesktops::{
  CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_SWITCHDESKTOP, OpenInputDesktop,
};
use windows::Win32::UI::Accessibility::IUIAutomationElement;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VIRTUAL_KEY, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::{
  GetCursorPos, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetForegroundWindow,
  SystemParametersInfoW, WindowFromPoint,
};
use windows::core::{BOOL, PWSTR};

use super::automation::Automation;
use super::input;
use super::person::Person;
use crate::hands::{Button, Handle, Point, Stop, Trouble, window};

const ASKS_ABOUT_RIGHTS: &str = "consent.exe";

/// What the person and all programs share. A test has one of its own, for nothing that it does may reach the real one.
pub trait Desk {
  /// Refused while the screen is locked, or while Windows asks about rights.
  fn is_free(&mut self) -> Result<(), Trouble>;

  fn front(&self) -> Option<Handle>;

  /// At the end always the one that is there now, also if none has come since the last question.
  fn fronts(&mut self) -> Vec<Came>;

  /// Windows does not always let it, so look at [`Desk::front`] after it.
  fn bring(&mut self, window: Handle);

  fn focus(&mut self) -> Option<Focus>;

  fn window_at(&self, point: Point) -> Option<Handle>;

  fn pointer(&self) -> Option<Point>;

  /// Zero as long as they hold a key or a button, for Windows says nothing more of it after its beginning.
  fn idle(&mut self) -> Result<Duration, Trouble>;

  /// What came before the first question is not known.
  fn touches(&mut self) -> Touches;

  fn is_modifier_held(&self) -> bool;

  fn has_no_animations(&self) -> bool;

  /// In one piece: nothing of the person comes between.
  fn send(&mut self, events: &[Event]) -> Result<(), Trouble>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Focus {
  pub window: Handle,
  /// Another number for another control. `None` if the app does not say, and then it can be any.
  pub control: Option<u32>,
  pub is_password: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Touches {
  pub mouse: Option<Instant>,
  pub click: Option<Hit>,
  /// Not Esc, which is for us, nor one that is only held together with others.
  pub key: Option<Instant>,
  /// Together with ctrl or alt, or Enter: only such a key opens a window.
  pub command: Option<Hit>,
  pub window_switch: Option<Instant>,
}

impl Touches {
  pub fn has_typed_since(&self, when: Instant) -> bool {
    self.key.is_some_and(|key| key > when)
  }
}

#[derive(Clone, Copy, Debug)]
pub struct Hit {
  pub when: Instant,
  pub window: Handle,
  pub process: u32,
}

impl Hit {
  /// All of it is asked at once, for a menu is gone after the click.
  pub fn on(window: Handle, when: Instant) -> Self {
    let window = window::root(window).unwrap_or(window);
    Self {
      when,
      window,
      process: window::process_of(window),
    }
  }
}

#[derive(Clone, Debug)]
pub struct Came {
  pub window: Handle,
  pub process: u32,
  pub owners: Vec<Handle>,
  pub when: Instant,
  /// By then, for what they have done afterwards has not brought it.
  pub touches: Touches,
}

impl Came {
  pub fn now(window: Handle, when: Instant, touches: Touches) -> Self {
    Self {
      window,
      process: window::process_of(window),
      owners: window::owners_from_the_nearest(window),
      when,
      touches,
    }
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
  Move(Point),
  Down(Button),
  Up(Button),
  Press(VIRTUAL_KEY),
  Lift(VIRTUAL_KEY),
  Sign(char),
  Wheel { down: i32, right: i32 },
}

pub struct ThisDesk {
  stop: Stop,
  person: Option<Person>,
  automation: Automation,
  focused: Option<IUIAutomationElement>,
  focuses: u32,
  holds: Option<Button>,
}

impl ThisDesk {
  pub fn new(stop: Stop, automation: Automation) -> Self {
    Self {
      stop,
      person: None,
      automation,
      focused: None,
      focuses: 0,
      holds: None,
    }
  }

  fn person(&mut self) -> Result<&Person, Trouble> {
    let person = match self.person.take() {
      Some(person) => person,
      None => Person::listen(self.stop.clone())?,
    };
    Ok(self.person.insert(person))
  }
}

impl Desk for ThisDesk {
  fn is_free(&mut self) -> Result<(), Trouble> {
    if is_locked() {
      return Err(Trouble::Refused(
        "The screen is locked, so no app can be used. The user has to unlock it.".into(),
      ));
    }
    match is_asked_about_rights() {
      true => Err(Trouble::Refused(
        "Windows asks the user about rights just now, and nothing can be done until they have answered. That is \
         theirs to decide: tell them, and go on afterwards."
          .into(),
      )),
      false => Ok(()),
    }
  }

  fn front(&self) -> Option<Handle> {
    window::front()
  }

  fn fronts(&mut self) -> Vec<Came> {
    match self.person() {
      Ok(person) => person.fronts(),
      Err(_) => {
        let front = self.front();
        let came = front.map(|front| Came::now(front, Instant::now(), Touches::default()));
        came.into_iter().collect()
      }
    }
  }

  fn bring(&mut self, window: Handle) {
    // Windows lets the program do it that has sent the last input. This one moves nothing and presses nothing, so it needs
    // nobody's yes: without it an app that we have started would keep the front that is the person's.
    input::nudge();
    // SAFETY: a window that is gone is refused.
    let _ = unsafe { SetForegroundWindow(window.into()) };
  }

  fn focus(&mut self) -> Option<Focus> {
    let keyboard = window::keyboard_in(0)?;
    let window = keyboard.focus.or(keyboard.active).or(self.front())?;
    let focused = self.automation.focused(self.focused.clone());
    if let Some(focused) = &focused {
      self.focused = Some(focused.element.clone());
      self.focuses += u32::from(!focused.is_as_before);
    }
    Some(Focus {
      window,
      control: focused.is_some().then_some(self.focuses),
      is_password: focused.is_some_and(|focused| focused.is_password),
    })
  }

  fn window_at(&self, point: Point) -> Option<Handle> {
    // SAFETY: it only asks which window is there.
    window::known(unsafe { WindowFromPoint(POINT { x: point.x, y: point.y }) })
  }

  fn pointer(&self) -> Option<Point> {
    let mut at = POINT::default();
    // SAFETY: `at` lives until it returns.
    unsafe { GetCursorPos(&mut at) }.ok()?;
    Some(Point { x: at.x, y: at.y })
  }

  fn idle(&mut self) -> Result<Duration, Trouble> {
    let holds = self.holds.map(input::key_of);
    let person = self.person()?;
    person.ends_the_call_by_esc();
    Ok(person.idle(holds))
  }

  fn touches(&mut self) -> Touches {
    self.person().map(Person::touches).unwrap_or_default()
  }

  fn is_modifier_held(&self) -> bool {
    // SAFETY: it only asks for the state of a key.
    let is_down = |key: &VIRTUAL_KEY| unsafe { GetAsyncKeyState(key.0.into()) } < 0;
    [VK_CONTROL, VK_SHIFT, VK_MENU].iter().any(is_down)
  }

  fn has_no_animations(&self) -> bool {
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

  fn send(&mut self, events: &[Event]) -> Result<(), Trouble> {
    input::send(events)?;
    for event in events {
      match event {
        Event::Down(button) => self.holds = Some(*button),
        Event::Up(_) => self.holds = None,
        _ => {}
      }
    }
    Ok(())
  }
}

fn is_locked() -> bool {
  let mut about = PWSTR::null();
  let mut length = 0;
  // SAFETY: Windows gives its own memory, which is as long as it says and is given back below.
  unsafe {
    let asked = WTSQuerySessionInformationW(None, WTS_CURRENT_SESSION, WTSSessionInfoEx, &mut about, &mut length);
    if asked.is_err() || about.is_null() {
      return false;
    }
    let is_whole = length as usize >= size_of::<WTSINFOEXW>();
    let about_it = about.0.cast::<WTSINFOEXW>();
    let is_locked = is_whole
      && (*about_it).Level == 1
      && (*about_it).Data.WTSInfoExLevel1.SessionFlags as u32 == WTS_SESSIONSTATE_LOCK;
    WTSFreeMemory(about.0.cast());
    is_locked
  }
}

/// On a screen of its own, or on this one if somebody has set it so.
fn is_asked_about_rights() -> bool {
  // SAFETY: the desktop is only opened, and closed again.
  match unsafe { OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_SWITCHDESKTOP) } {
    Ok(desktop) => {
      // SAFETY: we have just opened it.
      let _ = unsafe { CloseDesktop(desktop) };
      is_running(ASKS_ABOUT_RIGHTS)
    }
    Err(_) => true,
  }
}

fn is_running(program: &str) -> bool {
  let mut process = PROCESSENTRY32W {
    dwSize: size_of::<PROCESSENTRY32W>() as u32,
    ..Default::default()
  };
  // SAFETY: `process` says how large it is, and the list is closed at the end.
  unsafe {
    let Ok(all) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
      return false;
    };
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
    found
  }
}
