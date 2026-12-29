use std::time::{Duration, Instant};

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
use windows::Win32::UI::Accessibility::IUIAutomationElement;
use windows::Win32::UI::Input::KeyboardAndMouse::{
  GetAsyncKeyState, GetKeyboardLayout, VIRTUAL_KEY, VK_CONTROL, VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
  GetCursorPos, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetForegroundWindow,
  SystemParametersInfoW, WindowFromPoint,
};
use windows::core::{BOOL, PWSTR};

use super::automation::Automation;
use super::input;
use super::keys::{Installed, Layout};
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

  /// Whether they have typed or clicked in the app of that window, also if they went on somewhere else, or if nobody can say
  /// it for all of that time.
  fn has_the_person_been_in(&mut self, window: Handle, since: Instant) -> bool;

  fn is_modifier_held(&self) -> bool;

  fn has_no_animations(&self) -> bool;

  /// What the keys type in that window just now. `None` where something takes them to make other signs of several.
  fn layout(&mut self, window: Handle) -> Option<Box<dyn Layout>>;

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

  /// A list that drops down is a window of its own.
  pub fn is_in_the_app_of(&self, window: Handle) -> bool {
    self.window == window || self.process != 0 && self.process == window::process_of(window)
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
  person: Listener,
  automation: Automation,
  focused: Option<IUIAutomationElement>,
  focuses: u32,
  holds: Option<Button>,
}

impl ThisDesk {
  pub fn new(stop: Stop, automation: Automation) -> Self {
    Self {
      person: Listener::new(stop.clone(), Person::listen),
      stop,
      automation,
      focused: None,
      focuses: 0,
      holds: None,
    }
  }

  fn person(&mut self) -> Result<&Person, Trouble> {
    self.person.get()
  }
}

/// Windows can refuse it, and then it is tried again the next time that somebody asks.
struct Listener {
  stop: Stop,
  listen: fn(Stop) -> Result<Person, Trouble>,
  person: Option<Person>,
}

impl Listener {
  fn new(stop: Stop, listen: fn(Stop) -> Result<Person, Trouble>) -> Self {
    Self {
      stop,
      listen,
      person: None,
    }
  }

  fn get(&mut self) -> Result<&Person, Trouble> {
    let person = match self.person.take() {
      Some(person) => person,
      None => (self.listen)(self.stop.clone())?,
    };
    Ok(self.person.insert(person))
  }

  fn can_have_been_in(&mut self, window: Handle, since: Instant) -> bool {
    self.get().map_or(true, |person| person.can_have_been_in(window, since))
  }
}

impl Desk for ThisDesk {
  fn is_free(&mut self) -> Result<(), Trouble> {
    wait_for_desktop(desktop, || self.stop.wait(super::BEAT))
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

  fn has_the_person_been_in(&mut self, window: Handle, since: Instant) -> bool {
    self.person.can_have_been_in(window, since)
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

  fn layout(&mut self, window: Handle) -> Option<Box<dyn Layout>> {
    let caps_lock = self.person().ok()?.caps_lock();
    let layout = Installed::in_thread(window::thread_of(window), caps_lock)?;
    Some(Box::new(layout))
  }

  fn send(&mut self, events: &[Event]) -> Result<(), Trouble> {
    let focus = window::keyboard_in(0).and_then(|keyboard| keyboard.focus);
    // SAFETY: it only asks for the layout of a thread.
    let layout = unsafe { GetKeyboardLayout(focus.map_or(0, window::thread_of)) };
    input::send(events, layout)?;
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

enum Desktop {
  Free,
  Locked,
  Consent,
  Unavailable(windows::core::HRESULT),
}

fn desktop() -> Desktop {
  match is_locked() {
    Ok(true) => return Desktop::Locked,
    Ok(false) => {}
    Err(error) => return Desktop::Unavailable(error.code()),
  }
  // SAFETY: the desktop is only opened, and closed again.
  let input = match unsafe { OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_SWITCHDESKTOP) } {
    Ok(input) => input,
    Err(error) => return Desktop::Unavailable(error.code()),
  };
  // SAFETY: we have just opened it.
  let _ = unsafe { CloseDesktop(input) };
  match is_running(ASKS_ABOUT_RIGHTS) {
    Ok(true) => Desktop::Consent,
    Ok(false) => Desktop::Free,
    Err(error) => Desktop::Unavailable(error.code()),
  }
}

fn wait_for_desktop(
  mut check: impl FnMut() -> Desktop,
  mut pause: impl FnMut() -> Result<(), Trouble>,
) -> Result<(), Trouble> {
  // A desktop switch can be brief. Only the check may repeat, before aiming or sending anything.
  let mut left = 10;
  loop {
    let state = check();
    let part = match state {
      Desktop::Free => return Ok(()),
      Desktop::Locked => return Err(Trouble::Refused(
        "The screen is locked. Nothing was pressed in this step. Ask the user to unlock it, then look again.".into(),
      )),
      Desktop::Consent if left == 0 => return Err(Trouble::Refused(
        "Windows asks the user about rights. Nothing was pressed in this step. Tell the user and let them decide, then look again.".into(),
      )),
      Desktop::Unavailable(code) if left == 0 => return Err(Trouble::Refused(format!(
        "Windows did not let the input desktop be checked ({code:?}). Nothing was pressed in this step. Ask the user whether it is safe to continue, then look again."
      ))),
      Desktop::Consent => "consent",
      Desktop::Unavailable(_) => "desktop",
    };
    left -= 1;
    let _part = super::timing::start(part);
    pause()?;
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

#[cfg(test)]
mod tests {
  use std::cell::Cell;

  use windows::Win32::Foundation::E_ACCESSDENIED;

  use super::{Desktop, Handle, Instant, Listener, Person, Stop, Trouble, wait_for_desktop};
  use crate::hands::Why;

  #[test]
  fn hands_do_not_say_that_the_person_was_away_while_nobody_could_listen() {
    thread_local!(static ASKED: Cell<u32> = const { Cell::new(0) });
    let mut listener = Listener::new(Stop::never(), |stop| match ASKED.replace(ASKED.get() + 1) {
      0 | 1 => Err(Trouble::Refused("no hook".into())),
      _ => Ok(Person::without_hooks(stop)),
    });
    let window = Handle(4);
    let first_read = Instant::now();
    assert!(listener.get().is_err());
    assert!(listener.can_have_been_in(window, first_read));
    // Now it listens, but what they did before nobody has heard.
    assert!(listener.can_have_been_in(window, first_read));
    assert!(listener.get().is_ok());
    assert!(!listener.can_have_been_in(window, Instant::now()));
    assert_eq!(ASKED.get(), 3);
  }

  #[test]
  fn a_brief_desktop_switch_needs_a_fresh_clear_check() {
    let mut states = [Desktop::Unavailable(E_ACCESSDENIED), Desktop::Consent, Desktop::Free].into_iter();
    let mut waits = 0;
    wait_for_desktop(
      || states.next().unwrap(),
      || {
        waits += 1;
        Ok(())
      },
    )
    .unwrap();
    assert_eq!(waits, 2);
    assert!(states.next().is_none());
  }

  #[test]
  fn an_unavailable_desktop_or_pending_consent_still_refuses_the_step() {
    for consent in [false, true] {
      let mut waits = 0;
      let error = wait_for_desktop(
        || {
          if consent {
            Desktop::Consent
          } else {
            Desktop::Unavailable(E_ACCESSDENIED)
          }
        },
        || {
          waits += 1;
          assert!(waits <= 10);
          Ok(())
        },
      )
      .unwrap_err()
      .to_string();
      assert_eq!(waits, 10);
      assert!(
        error.contains(if consent { "rights" } else { "input desktop" }),
        "{error}"
      );
      assert!(
        error.contains("Nothing was pressed") && error.contains("look again"),
        "{error}"
      );
    }
  }

  #[test]
  fn a_lock_or_stop_during_a_desktop_switch_ends_the_wait() {
    let mut states = [Desktop::Unavailable(E_ACCESSDENIED), Desktop::Locked].into_iter();
    let error = wait_for_desktop(|| states.next().unwrap(), || Ok(())).unwrap_err();
    assert!(error.to_string().contains("locked"));
    let mut states = [Desktop::Consent, Desktop::Free].into_iter();
    let stopped = Trouble::Stopped(Why::Esc);
    assert_eq!(
      wait_for_desktop(|| states.next().unwrap(), || Err(stopped.clone())),
      Err(stopped)
    );
    assert_eq!(states.len(), 1);
  }
}
